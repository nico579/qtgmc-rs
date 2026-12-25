//! MSuper : une image préparée pour qu'on y cherche.
//!
//! On trouve d'où vient un bloc en le comparant à ceux d'une image voisine. Il faut pour cela trois
//! choses que l'image n'a pas. Des marges, où ses bords se répètent, car un bloc peut venir d'un peu
//! au-delà du cadre. Des images de plus en plus petites, où un grand mouvement devient petit : c'est
//! la pyramide (`pyramid`). Enfin les positions entre deux pixels, que calcule `subpel`.
//!
//! U et V sont entrelacés, U0 V0 U1 V1..., comme dans le format NV12 des cartes vidéo. Les deux blocs
//! de chroma que désigne un vecteur n'en font ainsi plus qu'un, deux fois plus large, et ce qui
//! compare deux blocs de luma sait aussi le lire.

use super::pyramid::pyramid;
use super::subpel::SubPixel;
use crate::clip::{Clip, Node};
use crate::plane::Plane;

/// Les images d'un clip, préparées pour ce qui se sert des vecteurs : MDegrain, MCompensate et
/// MFlowBlur. Ils savent où aller, et n'ont pas besoin de la pyramide.
#[derive(Clone)]
pub struct SuperClip {
    /// Le clip dont elles viennent.
    pub clip: Clip,
    pub node: Node<Super>,
}

/// Les mêmes pour ce qui cherche les vecteurs, MAnalyse et MRecalculate, avec ce qu'il leur faut
/// savoir du clip.
#[derive(Clone)]
pub struct SearchClip {
    pub node: Node<Super>,
    pub pel: usize,
    pub chroma: bool,
    pub xr: usize,
    pub yr: usize,
    pub w: usize,
    pub h: usize,
}

/// MSuper(pel, sharp, hpad=margin, vpad=margin, levels=1).
#[track_caller]
pub fn msuper(c: &Clip, sub: SubPixel, margin: usize, chroma: bool) -> SuperClip {
    SuperClip { clip: c.clone(), node: supers(c, sub, 1, margin, chroma) }
}

/// MSuper(pel, sharp, hpad=margin, vpad=margin, levels, rfilter=2).
#[track_caller]
pub fn msuper_search(c: &Clip, sub: SubPixel, levels: usize, margin: usize, chroma: bool) -> SearchClip {
    let chroma = chroma && !c.fmt.is_gray();
    let (xr, yr) = (1 << c.fmt.ssx, 1 << c.fmt.ssy);
    SearchClip { node: supers(c, sub, levels, margin, chroma), pel: sub.pel, chroma, xr, yr, w: c.fmt.w, h: c.fmt.h }
}

/// Chaque image du clip, préparée ; de sa luma seule si l'on ne demande pas la chroma.
#[track_caller]
fn supers(c: &Clip, sub: SubPixel, levels: usize, margin: usize, chroma: bool) -> Node<Super> {
    let (src, ratio) = (c.clone(), (1 << c.fmt.ssx, 1 << c.fmt.ssy));
    crate::clip::node(c.len(), move |n| {
        let image = src.get(n);
        let planes = if chroma { &image.planes[..] } else { &image.planes[..1] };
        Super::new(planes, sub, levels, margin, ratio)
    })
}

/// Une image préparée.
pub struct Super {
    /// La pyramide, du niveau le plus fin, seul à connaître les positions entre deux pixels, au plus
    /// grossier.
    pub(super) levels: Vec<Level>,
    /// Combien de fois la chroma est plus étroite, et moins haute, que la luma.
    pub(super) xr: usize,
    pub(super) yr: usize,
}

impl Super {
    /// Prépare les plans d'une image, tous ou la luma seule, sur `levels` niveaux, avec des marges de
    /// `margin` pixels de luma.
    pub fn new(planes: &[Plane], sub: SubPixel, levels: usize, margin: usize, (xr, yr): (usize, usize)) -> Super {
        let finest = Level {
            luma: PelPlane::padded([&planes[0]], (margin, margin)),
            uv: match planes {
                [_, u, v] => Some(PelPlane::padded([u, v], (margin / xr, margin / yr))),
                _ => None,
            },
        };
        let mut levels = pyramid(finest, levels, margin, (xr, yr));
        levels[0].luma.refine(sub);
        if let Some(uv) = &mut levels[0].uv {
            uv.refine(sub);
        }
        Super { levels, xr, yr }
    }

    /// Le niveau le plus fin, celui de l'image entière.
    pub fn finest(&self) -> &Level {
        &self.levels[0]
    }
}

/// Un niveau de la pyramide : la luma, et la chroma si on l'a demandée.
pub struct Level {
    pub luma: PelPlane,
    pub uv: Option<PelPlane<2>>,
}

impl Level {
    /// La chroma, pour qui ne peut pas s'en passer.
    pub(super) fn chroma(&self) -> &PelPlane<2> {
        self.uv.as_ref().expect("super clip sans chroma")
    }
}

/// Un plan avec ses marges, et ses positions entre deux pixels. Un pixel y compte C octets : un seul,
/// ou deux quand U et V sont entrelacés.
///
/// Pour les vecteurs, un pixel se divise en `pel` parts dans chaque sens. L'image vue de chacune des
/// pel² positions est calculée d'avance, et rangée dans un sous-plan : au demi-pixel, le plan
/// lui-même, puis le plan décalé d'un demi-pixel à droite, en bas, et des deux à la fois.
#[derive(Clone)]
pub struct PelPlane<const C: usize = 1> {
    /// La taille de l'image et ses marges, en pixels.
    pub w: usize,
    pub h: usize,
    pub hpad: usize,
    pub vpad: usize,
    /// Les octets d'une ligne et le nombre de lignes, marges comprises.
    pub pitch: usize,
    pub rows: usize,
    pub pel: usize,
    /// Les sous-plans, rangés par décalage à droite, puis en bas.
    pub sub: Vec<Vec<u8>>,
}

impl<const C: usize> PelPlane<C> {
    /// Un plan de l'image, ou deux que l'on entrelace, avec des marges.
    fn padded(src: [&Plane; C], margins: (usize, usize)) -> Self {
        PelPlane::build((src[0].w, src[0].h), margins, |y, line| pack_row(line, src.map(|p| p.row(y))))
    }

    /// Un plan construit ligne par ligne : `row(y, ligne)` écrit les `w` pixels de la ligne y. Dans
    /// les marges, le premier et le dernier pixel de chaque ligne se répètent, puis la première et la
    /// dernière ligne, coins compris (PadReferenceFrame).
    #[inline(always)]
    pub(super) fn build(
        (w, h): (usize, usize),
        (hpad, vpad): (usize, usize),
        mut row: impl FnMut(usize, &mut [u8]),
    ) -> Self {
        let (pitch, rows) = (C * (w + 2 * hpad), h + 2 * vpad);
        let mut buf = Vec::with_capacity(pitch * rows);
        for y in 0..h {
            let start = buf.len();
            let (left, rest) = grow(&mut buf, pitch).split_at_mut(C * hpad);
            let (body, right) = rest.split_at_mut(C * w);
            row(y, body);
            left.chunks_exact_mut(C).for_each(|p| p.copy_from_slice(&body[..C]));
            right.chunks_exact_mut(C).for_each(|p| p.copy_from_slice(&body[C * (w - 1)..]));
            // La première ligne tient lieu de celles du haut, et on la répète après elle : elles sont
            // toutes pareilles.
            for _ in 0..vpad * (usize::from(y == 0) + usize::from(y == h - 1)) {
                buf.extend_from_within(start..start + pitch);
            }
        }
        PelPlane { w, h, hpad, vpad, pitch, rows, pel: 1, sub: vec![buf] }
    }

    /// Le bloc qui commence à la position (x, y), comptée en parts de pixel depuis le coin de l'image
    /// (mvpGetPointer).
    #[inline(always)]
    pub fn at(&self, x: i32, y: i32) -> Patch<'_> {
        self.layout().patch(&self.sub, x, y)
    }

    /// Sa disposition, comptée depuis le coin de l'image.
    #[inline(always)]
    pub(super) fn layout(&self) -> Layout<C> {
        let corner = self.vpad * self.pitch + C * self.hpad;
        Layout { corner, bits: self.pel.trailing_zeros(), pitch: self.pitch }
    }
}

/// De quoi trouver un bloc dans un plan, et dans tous ceux de même taille.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Layout<const C: usize> {
    /// L'octet d'où l'on compte, le coin de l'image.
    corner: usize,
    /// Un pixel se divise en 2^bits parts dans chaque sens.
    bits: u32,
    pitch: usize,
}

impl<const C: usize> Layout<C> {
    /// Le bloc à x et y parts de pixel du coin, dans le plan de sous-plans `sub`. Les bits bas de chaque
    /// coordonnée, la place dans le pixel, désignent le sous-plan ; les autres, le pixel.
    #[inline(always)]
    pub(super) fn patch(self, sub: &[Vec<u8>], x: i32, y: i32) -> Patch<'_> {
        let Layout { corner, bits, pitch } = self;
        let pel = 1 << bits;
        let (right, down) = (x & (pel - 1), y & (pel - 1));
        let (x, y) = ((x - right) as isize, (y - down) as isize);
        let start = corner.wrapping_add_signed((y * pitch as isize + C as isize * x) >> bits);
        Patch { plane: &sub[(right + pel * down) as usize], start, pitch }
    }
}

/// Un bloc dans un plan : l'octet où il commence, et ce qui sépare une de ses lignes de la suivante.
/// Sa taille n'est pas dite : c'est celle des blocs de l'étape qui s'en sert.
#[derive(Clone, Copy)]
pub struct Patch<'a> {
    pub plane: &'a [u8],
    pub start: usize,
    pub pitch: usize,
}

impl<'a> Patch<'a> {
    /// Un bloc recopié d'un seul tenant : ses lignes, de `width` octets, se touchent.
    #[inline(always)]
    pub(super) fn packed(block: &'a [u8], width: usize) -> Self {
        Patch { plane: block, start: 0, pitch: width }
    }

    /// Sa ligne y, de `w` octets.
    #[inline(always)]
    pub(super) fn line(self, y: usize, w: usize) -> &'a [u8] {
        &self.plane[self.start + y * self.pitch..][..w]
    }

    /// Ses `h` lignes de `w` octets.
    #[inline(always)]
    pub(super) fn lines(self, (w, h): (usize, usize)) -> impl Iterator<Item = &'a [u8]> {
        (0..h).map(move |y| self.line(y, w))
    }

    /// Son adresse, une fois vérifié que ses `h` lignes de `w` octets sont dans le plan. On le vérifie
    /// d'un coup : ligne par ligne, pour un bloc de seize, cela coûterait plus que d'en faire la SAD.
    #[inline(always)]
    pub(super) fn address(self, size: (usize, usize)) -> *const u8 {
        assert!(fits(self.plane.len(), self.start, self.pitch, size), "bloc hors du plan");
        // SAFETY : le bloc commence dans le plan.
        unsafe { self.plane.as_ptr().add(self.start) }
    }
}

/// Vrai si un bloc de `h` lignes de `w` éléments, qui commence au rang `start` d'un tampon et dont les
/// lignes se suivent tous les `pitch`, y tient tout entier. Un début négatif, que `usize` rend immense,
/// ne passe pas.
#[inline(always)]
pub(super) fn fits(len: usize, start: usize, pitch: usize, (w, h): (usize, usize)) -> bool {
    start.checked_add(h.saturating_sub(1) * pitch + w).is_some_and(|end| end <= len)
}

/// Allonge `v` de `n` octets, et les rend, à écrire. Les zéros qu'on y met d'abord ne coûtent rien ou
/// presque : pour une ligne, ils sont encore dans le cache quand on écrit par-dessus.
pub(super) fn grow(v: &mut Vec<u8>, n: usize) -> &mut [u8] {
    let start = v.len();
    v.resize(start + n, 0);
    &mut v[start..]
}

/// La moyenne de deux octets, arrondie au-dessus (Average2).
#[inline(always)]
pub(super) fn average(a: u8, b: u8) -> u8 {
    ((u16::from(a) + u16::from(b) + 1) / 2) as u8
}

/// Celle de deux lignes, sur la longueur de `out`.
#[inline(always)]
pub(super) fn average_rows(out: &mut [u8], a: &[u8], b: &[u8]) {
    for ((o, &a), &b) in out.iter_mut().zip(a).zip(b) {
        *o = average(a, b);
    }
}

/// Une ligne de chacun des C plans en une seule : la luma telle quelle, ou U et V entrelacés.
#[inline(always)]
pub(super) fn pack_row<const C: usize>(out: &mut [u8], src: [&[u8]; C]) {
    match src[..] {
        [y] => out.copy_from_slice(y),
        [u, v] => interleave(out, u, v),
        _ => unreachable!("un plan de luma, ou deux de chroma"),
    }
}

crate::simd::multiversion! {
    /// Une ligne de U et une de V, un octet de chacune à tour de rôle.
    fn interleave(out: &mut [u8], u: &[u8], v: &[u8]) {
        for ((o, &u), &v) in out.chunks_exact_mut(2).zip(u).zip(v) {
            o[0] = u;
            o[1] = v;
        }
    }
}

crate::simd::multiversion! {
    /// L'inverse d'`interleave`.
    pub(super) fn deinterleave(uv: &[u8], u: &mut [u8], v: &mut [u8]) {
        for ((o, u), v) in uv.chunks_exact(2).zip(u).zip(v) {
            *u = o[0];
            *v = o[1];
        }
    }
}

/// Appelle `f::<N>` pour des lignes de `$width` octets : N vaut cette largeur si c'est l'une des plus
/// courantes, et zéro pour les autres. Le compilateur connaît alors la longueur d'une ligne, qui tient
/// dans un registre ou deux, et n'appelle pas une fonction pour la copier.
macro_rules! with_width {
    ($width:expr, $f:ident($($arg:expr),*)) => {
        match $width {
            2 => $f::<2>($($arg),*),
            4 => $f::<4>($($arg),*),
            8 => $f::<8>($($arg),*),
            16 => $f::<16>($($arg),*),
            32 => $f::<32>($($arg),*),
            _ => $f::<0>($($arg),*),
        }
    };
}
pub(super) use with_width;

/// Remplit `out` du bloc `from`, recopié d'un seul tenant ; ses lignes font `width` octets. MAnalyse en
/// copie un par bloc et par niveau.
#[inline]
pub(super) fn read_block(from: Patch, width: usize, out: &mut [u8]) {
    with_width!(width, copy_lines(from, width, out))
}

fn copy_lines<const N: usize>(from: Patch, width: usize, out: &mut [u8]) {
    let n = if N > 0 { N } else { width };
    assert_eq!(n, width);
    let (first, pitch) = (from.address((n, out.len() / n)), from.pitch);
    for (y, line) in out.chunks_exact_mut(n).enumerate() {
        // SAFETY : `address` vient de vérifier toutes les lignes du bloc.
        unsafe { std::ptr::copy_nonoverlapping(first.add(y * pitch), line.as_mut_ptr(), n) };
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// Des octets au hasard, dont un sur cinq vaut 0 ou 255, pour éprouver les saturations.
    pub(in crate::mvtools) fn random_bytes(n: usize, rng: &mut Lcg) -> Vec<u8> {
        (0..n).map(|_| if rng.below(5) == 0 { 255 * rng.below(2) as u8 } else { rng.byte() }).collect()
    }

    /// Un plan dont tous les octets sont tirés au hasard, marges comprises : une lecture hors de la
    /// place attendue s'y verrait.
    pub(in crate::mvtools) fn random_plane(
        (w, h): (usize, usize),
        (hpad, vpad): (usize, usize),
        rng: &mut Lcg,
    ) -> PelPlane {
        let (pitch, rows) = (w + 2 * hpad, h + 2 * vpad);
        PelPlane { w, h, hpad, vpad, pitch, rows, pel: 1, sub: vec![random_bytes(pitch * rows, rng)] }
    }

    /// L'image `body` posée dans un cadre noir : c'est ainsi que MVTools commence.
    pub(in crate::mvtools) fn framed(
        body: &[u8],
        (w, h): (usize, usize),
        (hpad, vpad): (usize, usize),
    ) -> PelPlane {
        let (pitch, rows) = (w + 2 * hpad, h + 2 * vpad);
        let mut buf = vec![0u8; pitch * rows];
        for (y, line) in body.chunks_exact(w).enumerate() {
            buf[(vpad + y) * pitch + hpad..][..w].copy_from_slice(line);
        }
        PelPlane { w, h, hpad, vpad, pitch, rows, pel: 1, sub: vec![buf] }
    }

    /// Il en prolonge ensuite les lignes, puis les colonnes.
    pub(in crate::mvtools) fn padded_naive(body: &[u8], size: (usize, usize), margins: (usize, usize)) -> PelPlane {
        let mut plane = framed(body, size, margins);
        let PelPlane { w, h, hpad, vpad, pitch, rows, .. } = plane;
        let buf = &mut plane.sub[0];
        for line in buf.chunks_exact_mut(pitch) {
            let (first, last) = (line[hpad], line[hpad + w - 1]);
            line[..hpad].fill(first);
            line[hpad + w..].fill(last);
        }
        for y in (0..vpad).chain(vpad + h..rows) {
            let edge = y.clamp(vpad, vpad + h - 1) * pitch;
            buf.copy_within(edge..edge + pitch, y * pitch);
        }
        plane
    }

    /// U et V en alternance, comme `Super` les range.
    pub(in crate::mvtools) fn interleaved(u: &PelPlane, v: &PelPlane) -> PelPlane<2> {
        let mix = |(u, v): (&Vec<u8>, &Vec<u8>)| u.iter().zip(v).flat_map(|(&u, &v)| [u, v]).collect();
        let PelPlane { w, h, hpad, vpad, pitch, rows, pel, .. } = *u;
        PelPlane { w, h, hpad, vpad, pitch: 2 * pitch, rows, pel, sub: u.sub.iter().zip(&v.sub).map(mix).collect() }
    }

    pub(in crate::mvtools) fn assert_same_plane<const C: usize>(got: &PelPlane<C>, want: &PelPlane<C>, what: &str) {
        let shape = |p: &PelPlane<C>| [p.w, p.h, p.hpad, p.vpad, p.pitch, p.rows, p.pel, p.sub.len()];
        assert_eq!(shape(got), shape(want), "{what}");
        for (i, (got, want)) in got.sub.iter().zip(&want.sub).enumerate() {
            assert!(got == want, "{what}, sous-plan {i}");
        }
    }

    /// Le plan construit ligne par ligne vaut celui de MVTools, même d'une seule ligne ou d'une seule
    /// colonne, et sans marge d'un côté ou de l'autre.
    #[test]
    fn build_matches_naive_padding() {
        let mut rng = Lcg(7);
        let shapes = [
            ((13, 9), (4, 4)),
            ((1, 1), (3, 2)),
            ((5, 1), (2, 3)),
            ((1, 4), (0, 1)),
            ((8, 3), (2, 0)),
            ((688, 7), (16, 16)),
        ];
        for (size, margins) in shapes {
            let body = random_bytes(size.0 * size.1, &mut rng);
            let row = |y: usize, line: &mut [u8]| line.copy_from_slice(&body[y * size.0..][..size.0]);
            let what = format!("{size:?}, marges de {margins:?}");
            assert_same_plane(&PelPlane::<1>::build(size, margins, row), &padded_naive(&body, size, margins), &what);
        }
    }

    /// Une image et sa chroma, préparées ensemble, valent leurs trois plans préparés chacun de son
    /// côté, positions entre deux pixels comprises.
    #[test]
    fn super_matches_separate_planes() {
        let mut rng = Lcg(17);
        let (size, sub) = ((96, 64), SubPixel::wiener(2));
        for ratio @ (xr, yr) in [(1, 1), (2, 1), (2, 2)] {
            let chroma = |(w, h): (usize, usize)| (w / xr, h / yr);
            let mut alone = |size: (usize, usize), margins| {
                let bytes = random_bytes(size.0 * size.1, &mut rng);
                let mut plane = padded_naive(&bytes, size, margins);
                plane.refine(sub);
                (Plane::from_vec(size.0, size.1, bytes), plane)
            };
            let (y, luma) = alone(size, (16, 16));
            let (u, padded_u) = alone(chroma(size), chroma((16, 16)));
            let (v, padded_v) = alone(chroma(size), chroma((16, 16)));

            let sup = Super::new(&[y, u, v], sub, 1, 16, ratio);
            let what = format!("chroma réduite de {ratio:?}");
            assert_same_plane(&sup.finest().luma, &luma, &what);
            assert_same_plane(sup.finest().uv.as_ref().unwrap(), &interleaved(&padded_u, &padded_v), &what);
        }
        let gray = Super::new(&[Plane::filled(96, 64, 0)], sub, 1, 16, (1, 1));
        assert!(gray.finest().uv.is_none());
    }
}
