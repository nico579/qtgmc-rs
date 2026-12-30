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
use crate::clip::{Clip, Format, Node};
use crate::pixel::{Depth, Pixel, Wide};
use crate::plane::Plane;
use crate::pool::Pixels;

/// Les images d'un clip, préparées pour ce qui se sert des vecteurs : MDegrain, MCompensate et
/// MFlowBlur. Ils savent où aller, et n'ont pas besoin de la pyramide.
#[derive(Clone)]
pub struct SuperClip<P = u8> {
    /// Le clip dont elles viennent.
    pub clip: Clip<P>,
    pub node: Node<Super<P>>,
}

/// Les mêmes pour ce qui cherche les vecteurs, MAnalyse et MRecalculate, avec ce qu'il leur faut
/// savoir du clip.
#[derive(Clone)]
pub struct SearchClip<P = u8> {
    pub node: Node<Super<P>>,
    pub fmt: Format,
    pub pel: usize,
    /// Les réductions de la chroma, en largeur et en hauteur, si on l'a préparée.
    pub chroma: Option<(usize, usize)>,
}

/// MSuper(pel, sharp, hpad=margin, vpad=margin, levels=1).
#[track_caller]
pub fn msuper<P: Pixel>(c: &Clip<P>, sub: SubPixel, margin: usize, chroma: bool) -> SuperClip<P> {
    SuperClip { clip: c.clone(), node: supers(c, sub, 1, margin, chroma) }
}

/// MSuper(pel, sharp, hpad=margin, vpad=margin, levels, rfilter=2).
#[track_caller]
pub fn msuper_search<P: Pixel>(
    c: &Clip<P>,
    sub: SubPixel,
    levels: usize,
    margin: usize,
    chroma: bool,
) -> SearchClip<P> {
    let chroma = chroma && !c.fmt.is_gray();
    let node = supers(c, sub, levels, margin, chroma);
    SearchClip { node, fmt: c.fmt, pel: sub.pel, chroma: chroma.then_some((1 << c.fmt.ssx, 1 << c.fmt.ssy)) }
}

/// Chaque image du clip, préparée ; de sa luma seule si l'on ne demande pas la chroma.
#[track_caller]
fn supers<P: Pixel>(
    c: &Clip<P>,
    sub: SubPixel,
    levels: usize,
    margin: usize,
    chroma: bool,
) -> Node<Super<P>> {
    let (src, ratio) = (c.clone(), (1 << c.fmt.ssx, 1 << c.fmt.ssy));
    crate::clip::node(c.len(), move |n| {
        let image = src.get(n);
        let planes = if chroma { &image.planes[..] } else { &image.planes[..1] };
        Super::new(planes, sub, levels, margin, ratio, src.fmt.depth)
    })
}

/// Une image préparée.
pub struct Super<P = u8> {
    /// La pyramide, du niveau le plus fin, seul à connaître les positions entre deux pixels, au plus
    /// grossier.
    pub(super) levels: Vec<Level<P>>,
    /// Combien de fois la chroma est plus étroite, et moins haute, que la luma.
    pub(super) xr: usize,
    pub(super) yr: usize,
    pub(super) depth: Depth,
}

impl<P: Pixel> Super<P> {
    /// Prépare les plans d'une image, tous ou la luma seule, sur `levels` niveaux, avec des marges de
    /// `margin` pixels de luma.
    pub fn new(
        planes: &[Plane<P>],
        sub: SubPixel,
        levels: usize,
        margin: usize,
        (xr, yr): (usize, usize),
        depth: Depth,
    ) -> Self {
        let finest = Level {
            luma: PelPlane::padded([&planes[0]], (margin, margin)),
            uv: match planes {
                [_, u, v] => Some(PelPlane::padded([u, v], (margin / xr, margin / yr))),
                _ => None,
            },
        };
        let mut levels = pyramid(finest, levels, margin, (xr, yr));
        levels[0].luma.refine(sub, depth);
        if let Some(uv) = &mut levels[0].uv {
            uv.refine(sub, depth);
        }
        Super { levels, xr, yr, depth }
    }

    /// Le niveau le plus fin, celui de l'image entière.
    pub fn finest(&self) -> &Level<P> {
        &self.levels[0]
    }
}

/// Un niveau de la pyramide : la luma, et la chroma si on l'a demandée.
pub struct Level<P = u8> {
    pub luma: PelPlane<P>,
    pub uv: Option<PelPlane<P, 2>>,
}

impl<P> Level<P> {
    /// La chroma, pour qui ne peut pas s'en passer.
    pub(super) fn chroma(&self) -> &PelPlane<P, 2> {
        self.uv.as_ref().expect("super clip sans chroma")
    }
}

/// Un plan avec ses marges, et ses positions entre deux pixels. Un pixel y compte C valeurs : une seule,
/// ou deux quand U et V sont entrelacés.
///
/// Pour les vecteurs, un pixel se divise en `pel` parts dans chaque sens. L'image vue de chacune des
/// pel² positions est calculée d'avance, et rangée dans un sous-plan : au demi-pixel, le plan
/// lui-même, puis le plan décalé d'un demi-pixel à droite, en bas, et des deux à la fois.
pub struct PelPlane<P = u8, const C: usize = 1> {
    /// La taille de l'image et ses marges, en pixels.
    pub w: usize,
    pub h: usize,
    pub hpad: usize,
    pub vpad: usize,
    /// Les valeurs d'une ligne et le nombre de lignes, marges comprises.
    pub pitch: usize,
    pub rows: usize,
    pub pel: usize,
    /// Les sous-plans, rangés par décalage à droite, puis en bas.
    pub sub: Vec<Pixels<P>>,
}

impl<P: Pixel, const C: usize> PelPlane<P, C> {
    /// Un plan de l'image, ou deux que l'on entrelace, avec des marges.
    fn padded(src: [&Plane<P>; C], margins: (usize, usize)) -> Self {
        PelPlane::build((src[0].w, src[0].h), margins, |y, line| pack_row(line, src.map(|p| p.row(y))))
    }

    /// Un plan construit ligne par ligne : `row(y, ligne)` écrit les `w` pixels de la ligne y. Dans
    /// les marges, le premier et le dernier pixel de chaque ligne se répètent, puis la première et la
    /// dernière ligne, coins compris (PadReferenceFrame).
    #[inline(always)]
    pub(super) fn build(
        (w, h): (usize, usize),
        (hpad, vpad): (usize, usize),
        mut row: impl FnMut(usize, &mut [P]),
    ) -> Self {
        let (pitch, rows) = (C * (w + 2 * hpad), h + 2 * vpad);
        let mut buf = P::pool().room(pitch * rows);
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
        PelPlane { w, h, hpad, vpad, pitch, rows, pel: 1, sub: vec![buf.into()] }
    }

    /// Le bloc qui commence à la position (x, y), comptée en parts de pixel depuis le coin de l'image
    /// (mvpGetPointer).
    #[inline(always)]
    pub fn at(&self, x: i32, y: i32) -> Patch<'_, P> {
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
    /// Le rang d'où l'on compte, le coin de l'image.
    corner: usize,
    /// Un pixel se divise en 2^bits parts dans chaque sens.
    bits: u32,
    pitch: usize,
}

impl<const C: usize> Layout<C> {
    /// Le bloc à x et y parts de pixel du coin, dans le plan de sous-plans `sub`. Les bits bas de chaque
    /// coordonnée, la place dans le pixel, désignent le sous-plan ; les autres, le pixel.
    #[inline(always)]
    pub(super) fn patch<P>(self, sub: &[Pixels<P>], x: i32, y: i32) -> Patch<'_, P> {
        let Layout { corner, bits, pitch } = self;
        let pel = 1 << bits;
        let (right, down) = (x & (pel - 1), y & (pel - 1));
        let (x, y) = ((x - right) as isize, (y - down) as isize);
        let start = corner.wrapping_add_signed((y * pitch as isize + C as isize * x) >> bits);
        Patch { plane: &sub[(right + pel * down) as usize], start, pitch }
    }
}

/// Un bloc dans un plan : le rang où il commence, et ce qui sépare une de ses lignes de la suivante.
/// Sa taille n'est pas dite : c'est celle des blocs de l'étape qui s'en sert.
#[derive(Clone, Copy)]
pub struct Patch<'a, P = u8> {
    pub plane: &'a [P],
    pub start: usize,
    pub pitch: usize,
}

impl<'a, P: Pixel> Patch<'a, P> {
    /// Un bloc recopié d'un seul tenant : ses lignes, de `width` valeurs, se touchent.
    #[inline(always)]
    pub(super) fn packed(block: &'a [P], width: usize) -> Self {
        Patch { plane: block, start: 0, pitch: width }
    }

    /// Sa ligne y, de `w` valeurs.
    #[inline(always)]
    pub(super) fn line(self, y: usize, w: usize) -> &'a [P] {
        &self.plane[self.start + y * self.pitch..][..w]
    }

    /// Ses `h` lignes de `w` valeurs.
    #[inline(always)]
    pub(super) fn lines(self, (w, h): (usize, usize)) -> impl Iterator<Item = &'a [P]> {
        (0..h).map(move |y| self.line(y, w))
    }

    /// Son adresse, une fois vérifié que ses `h` lignes de `w` valeurs sont dans le plan. On le vérifie
    /// d'un coup : ligne par ligne, pour un bloc de seize, cela coûterait plus que d'en faire la SAD.
    #[inline(always)]
    pub(super) fn address(self, size: (usize, usize)) -> *const P {
        assert!(fits(self.plane.len(), self.start, self.pitch, size), "bloc hors du plan");
        // SAFETY : le bloc commence dans le plan.
        unsafe { self.plane.as_ptr().add(self.start) }
    }

    /// Le même, si ses pixels sont des octets (`Pixel::bytes`).
    #[cfg(target_feature = "sse2")]
    #[inline(always)]
    pub(super) fn bytes(self) -> Option<Patch<'a>> {
        P::bytes([self.plane]).map(|[plane]| Patch { plane, start: self.start, pitch: self.pitch })
    }
}

/// Vrai si un bloc de `h` lignes de `w` éléments, qui commence au rang `start` d'un tampon et dont les
/// lignes se suivent tous les `pitch`, y tient tout entier. Un début négatif, que `usize` rend immense,
/// ne passe pas.
#[inline(always)]
pub(super) fn fits(len: usize, start: usize, pitch: usize, (w, h): (usize, usize)) -> bool {
    start.checked_add(h.saturating_sub(1) * pitch + w).is_some_and(|end| end <= len)
}

/// Allonge `v` de `n` pixels, et les rend, à écrire. Les zéros qu'on y met d'abord ne coûtent rien ou
/// presque : pour une ligne, ils sont encore dans le cache quand on écrit par-dessus.
pub(super) fn grow<P: Pixel>(v: &mut Vec<P>, n: usize) -> &mut [P] {
    let start = v.len();
    v.resize(start + n, P::default());
    &mut v[start..]
}

/// La moyenne de deux pixels, arrondie au-dessus (Average2).
#[inline(always)]
pub(super) fn average<P: Pixel>(a: P, b: P) -> P {
    P::narrow((a.wide() + b.wide() + P::Wide::new(1)) >> 1)
}

/// Celle de deux lignes, sur la longueur de `out`.
#[inline(always)]
pub(super) fn average_rows<P: Pixel>(out: &mut [P], a: &[P], b: &[P]) {
    for ((o, &a), &b) in out.iter_mut().zip(a).zip(b) {
        *o = average(a, b);
    }
}

/// Une ligne de chacun des C plans en une seule : la luma telle quelle, ou U et V entrelacés.
#[inline(always)]
pub(super) fn pack_row<P: Pixel, const C: usize>(out: &mut [P], src: [&[P]; C]) {
    match src[..] {
        [y] => out.copy_from_slice(y),
        [u, v] => interleave(out, u, v),
        _ => unreachable!("un plan de luma, ou deux de chroma"),
    }
}

crate::simd::multiversion! {
    /// Une ligne de U et une de V, une valeur de chacune à tour de rôle.
    fn interleave<P: Pixel>(out: &mut [P], u: &[P], v: &[P]) {
        for ((o, &u), &v) in out.chunks_exact_mut(2).zip(u).zip(v) {
            o[0] = u;
            o[1] = v;
        }
    }
}

crate::simd::multiversion! {
    /// L'inverse d'`interleave`.
    pub(super) fn deinterleave<P: Pixel>(uv: &[P], u: &mut [P], v: &mut [P]) {
        for ((o, u), v) in uv.chunks_exact(2).zip(u).zip(v) {
            *u = o[0];
            *v = o[1];
        }
    }
}

/// Appelle `f::<_, N>` pour des lignes de `$width` valeurs : N vaut cette largeur si c'est l'une des plus
/// courantes, et zéro pour les autres. Le compilateur connaît alors la longueur d'une ligne, qui tient
/// dans un registre ou deux, et n'appelle pas une fonction pour la copier.
macro_rules! with_width {
    ($width:expr, $f:ident($($arg:expr),*)) => {
        match $width {
            2 => $f::<_, 2>($($arg),*),
            4 => $f::<_, 4>($($arg),*),
            8 => $f::<_, 8>($($arg),*),
            16 => $f::<_, 16>($($arg),*),
            32 => $f::<_, 32>($($arg),*),
            _ => $f::<_, 0>($($arg),*),
        }
    };
}
pub(super) use with_width;

/// Remplit `out` du bloc `from`, recopié d'un seul tenant ; ses lignes font `width` valeurs. MAnalyse en
/// copie un par bloc et par niveau.
#[inline]
pub(super) fn read_block<P: Pixel>(from: Patch<P>, width: usize, out: &mut [P]) {
    with_width!(width, copy_lines(from, width, out))
}

fn copy_lines<P: Pixel, const N: usize>(from: Patch<P>, width: usize, out: &mut [P]) {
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

    impl<P: Pixel, const C: usize> Clone for PelPlane<P, C> {
        fn clone(&self) -> Self {
            PelPlane { sub: self.sub.clone(), ..*self }
        }
    }

    /// Des pixels au hasard, dont un sur cinq est tout noir ou tout blanc, pour éprouver les saturations.
    pub(in crate::mvtools) fn random_pixels<P: Pixel>(n: usize, depth: Depth, rng: &mut Lcg) -> Vec<P> {
        let mut pixel = || match rng.below(5) {
            0 => P::new(depth.peak() * rng.below(2) as i32),
            _ => P::new(rng.bits(depth.bits())),
        };
        (0..n).map(|_| pixel()).collect()
    }

    /// De même, des octets.
    pub(in crate::mvtools) fn random_bytes(n: usize, rng: &mut Lcg) -> Vec<u8> {
        random_pixels(n, Depth::EIGHT, rng)
    }

    /// Un plan dont tous les pixels sont tirés au hasard, marges comprises : une lecture hors de la
    /// place attendue s'y verrait.
    pub(in crate::mvtools) fn random_plane<P: Pixel>(
        (w, h): (usize, usize),
        (hpad, vpad): (usize, usize),
        depth: Depth,
        rng: &mut Lcg,
    ) -> PelPlane<P> {
        let (pitch, rows) = (w + 2 * hpad, h + 2 * vpad);
        let sub = vec![random_pixels(pitch * rows, depth, rng).into()];
        PelPlane { w, h, hpad, vpad, pitch, rows, pel: 1, sub }
    }

    /// L'image `body` posée dans un cadre noir : c'est ainsi que MVTools commence.
    pub(in crate::mvtools) fn framed<P: Pixel>(
        body: &[P],
        (w, h): (usize, usize),
        (hpad, vpad): (usize, usize),
    ) -> PelPlane<P> {
        let (pitch, rows) = (w + 2 * hpad, h + 2 * vpad);
        let mut buf = vec![P::default(); pitch * rows];
        for (y, line) in body.chunks_exact(w).enumerate() {
            buf[(vpad + y) * pitch + hpad..][..w].copy_from_slice(line);
        }
        PelPlane { w, h, hpad, vpad, pitch, rows, pel: 1, sub: vec![buf.into()] }
    }

    /// Il en prolonge ensuite les lignes, puis les colonnes.
    pub(in crate::mvtools) fn padded_naive<P: Pixel>(
        body: &[P],
        size: (usize, usize),
        margins: (usize, usize),
    ) -> PelPlane<P> {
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
    pub(in crate::mvtools) fn interleaved<P: Pixel>(u: &PelPlane<P>, v: &PelPlane<P>) -> PelPlane<P, 2> {
        let mix = |(u, v): (&Pixels<P>, &Pixels<P>)| -> Pixels<P> {
            u.iter().zip(v.iter()).flat_map(|(&u, &v)| [u, v]).collect::<Vec<P>>().into()
        };
        let PelPlane { w, h, hpad, vpad, pitch, rows, pel, .. } = *u;
        PelPlane { w, h, hpad, vpad, pitch: 2 * pitch, rows, pel, sub: u.sub.iter().zip(&v.sub).map(mix).collect() }
    }

    pub(in crate::mvtools) fn assert_same_plane<P: Pixel, const C: usize>(
        got: &PelPlane<P, C>,
        want: &PelPlane<P, C>,
        what: &str,
    ) {
        let shape = |p: &PelPlane<P, C>| [p.w, p.h, p.hpad, p.vpad, p.pitch, p.rows, p.pel, p.sub.len()];
        assert_eq!(shape(got), shape(want), "{what}");
        for (i, (got, want)) in got.sub.iter().zip(&want.sub).enumerate() {
            assert!(got == want, "{what}, sous-plan {i}");
        }
    }

    /// Le plan construit ligne par ligne vaut celui de MVTools, même d'une seule ligne ou d'une seule
    /// colonne, et sans marge d'un côté ou de l'autre.
    #[test]
    fn build_matches_naive_padding() {
        build_matches_naive_padding_on::<u8>(8);
        build_matches_naive_padding_on::<u16>(12);
    }

    fn build_matches_naive_padding_on<P: Pixel>(bits: u32) {
        let (mut rng, depth) = (Lcg(7), Depth::new(bits).unwrap());
        let shapes = [
            ((13, 9), (4, 4)),
            ((1, 1), (3, 2)),
            ((5, 1), (2, 3)),
            ((1, 4), (0, 1)),
            ((8, 3), (2, 0)),
            ((688, 7), (16, 16)),
        ];
        for (size, margins) in shapes {
            let body: Vec<P> = random_pixels(size.0 * size.1, depth, &mut rng);
            let row = |y: usize, line: &mut [P]| line.copy_from_slice(&body[y * size.0..][..size.0]);
            let what = format!("{size:?}, marges de {margins:?}, {bits} bits");
            let built = PelPlane::<P, 1>::build(size, margins, row);
            assert_same_plane(&built, &padded_naive(&body, size, margins), &what);
        }
    }

    /// Une image et sa chroma, préparées ensemble, valent leurs trois plans préparés chacun de son
    /// côté, positions entre deux pixels comprises.
    #[test]
    fn super_matches_separate_planes() {
        super_matches_separate_planes_on::<u8>(8);
        super_matches_separate_planes_on::<u16>(10);
    }

    fn super_matches_separate_planes_on<P: Pixel>(bits: u32) {
        let (mut rng, depth) = (Lcg(17), Depth::new(bits).unwrap());
        let (size, sub) = ((96, 64), SubPixel::wiener(2));
        for ratio @ (xr, yr) in [(1, 1), (2, 1), (2, 2)] {
            let chroma = |(w, h): (usize, usize)| (w / xr, h / yr);
            let mut alone = |size: (usize, usize), margins| {
                let pixels: Vec<P> = random_pixels(size.0 * size.1, depth, &mut rng);
                let mut plane = padded_naive(&pixels, size, margins);
                plane.refine(sub, depth);
                (Plane::from_vec(size.0, size.1, pixels), plane)
            };
            let (y, luma) = alone(size, (16, 16));
            let (u, padded_u) = alone(chroma(size), chroma((16, 16)));
            let (v, padded_v) = alone(chroma(size), chroma((16, 16)));

            let sup = Super::new(&[y, u, v], sub, 1, 16, ratio, depth);
            let what = format!("chroma réduite de {ratio:?}, {bits} bits");
            assert_same_plane(&sup.finest().luma, &luma, &what);
            assert_same_plane(sup.finest().uv.as_ref().unwrap(), &interleaved(&padded_u, &padded_v), &what);
        }
        let gray = Super::new(&[Plane::filled(96, 64, P::default())], sub, 1, 16, (1, 1), depth);
        assert!(gray.finest().uv.is_none());
    }
}
