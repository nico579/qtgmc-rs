//! Recomposer une image avec des blocs qui se recouvrent (Overlap.cpp).
//!
//! Des blocs posés bord à bord laisseraient voir leurs joints. On les fait donc se recouvrir, et
//! chacun s'efface vers ses bords à mesure que son voisin monte, selon une fenêtre en cos² ; en tout
//! point, les fenêtres font ensemble 1, ou 2048 en entiers. L'image est la somme des blocs, chacun
//! multiplié par sa fenêtre : OBMC, *overlapped block motion compensation*.
//!
//! Les blocs s'ajoutent ici un à un, comme dans MVTools. `strips` va plus vite quand le recouvrement
//! est de moitié ; les préréglages rapides, avec leurs blocs de 32 qui se recouvrent de 8, passent par
//! ici. Le noyau de chaque processeur, `x86` ou `neon`, moyenne un bloc, le multiplie par sa fenêtre et
//! l'ajoute aux sommes d'un seul tenant. MVTools passe par un bloc intermédiaire, et `add_base` aussi,
//! qui sert pour ce que les noyaux ne traitent pas.

#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_feature = "sse2")]
mod x86;
#[cfg(target_arch = "aarch64")]
use neon as kernels;
#[cfg(target_feature = "sse2")]
use x86 as kernels;

#[cfg(target_arch = "aarch64")]
pub(super) use neon::over;

use super::planes::{Patch, deinterleave, grow, read_block, with_width};
use super::{Mv, VectorField};
use crate::pixel::{Depth, Pixel, Sum, recast};
use crate::plane::Plane;

/// La grille des blocs sur un plan. Les largeurs sont en valeurs : un pixel de la chroma entrelacée en
/// compte deux.
#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub(super) nbx: usize,
    pub(super) nby: usize,
    /// La taille d'un bloc, et ce qu'il partage avec le suivant.
    pub(super) bsx: usize,
    pub(super) bsy: usize,
    pub(super) ovx: usize,
    pub(super) ovy: usize,
    /// Valeurs par pixel.
    c: usize,
    /// D'un bloc au suivant, dans l'unité des vecteurs, qui sont ceux de la luma, et de combien de
    /// bits les réduire à la taille du plan.
    step: i32,
    xsub: u32,
    ysub: u32,
    /// La profondeur du plan.
    pub(super) depth: Depth,
}

impl Grid {
    /// La grille du champ `field` sur un plan réduit de `sx` et `sy`, qui compte `c` valeurs par pixel.
    pub(super) fn new(field: &VectorField, sx: usize, sy: usize, c: usize) -> Grid {
        let (blocks, overlap) = (field.blocks, field.blocks.overlap());
        Grid {
            nbx: blocks.nbx,
            nby: blocks.nby,
            bsx: c * (blocks.blk / sx),
            bsy: blocks.blk / sy,
            ovx: c * (overlap / sx),
            ovy: overlap / sy,
            c,
            step: (blocks.step * field.pel) as i32,
            xsub: sx.trailing_zeros(),
            ysub: sy.trailing_zeros(),
            depth: field.depth,
        }
    }

    /// Ce qui sépare un bloc du suivant, à droite et en bas.
    pub(super) fn steps(&self) -> (usize, usize) {
        (self.bsx - self.ovx, self.bsy - self.ovy)
    }

    /// Ce que les blocs couvrent du plan : tant de valeurs par ligne, et tant de lignes.
    pub(super) fn covered(&self) -> (usize, usize) {
        let (stepx, stepy) = self.steps();
        (stepx * self.nbx + self.ovx, stepy * self.nby + self.ovy)
    }

    /// Le coin du bloc (bx, by) au bout du vecteur `v`, dans l'unité des vecteurs, mais du plan.
    #[inline(always)]
    pub(super) fn at(&self, bx: usize, by: usize, v: Mv) -> (i32, i32) {
        ((bx as i32 * self.step + v.x) >> self.xsub, (by as i32 * self.step + v.y) >> self.ysub)
    }
}

/// Les neuf fenêtres d'une grille, sur 2048. Un bloc du bord de l'image n'a pas de voisin de ce côté :
/// sa fenêtre n'y descend pas. Il y a donc trois rangées de fenêtres, pour les blocs du haut, du milieu
/// et du bas, et dans chacune, celle de gauche, celle du milieu et celle de droite.
pub(super) struct OverlapWindows {
    pub(super) win: Vec<Vec<i16>>,
}

impl OverlapWindows {
    /// Les fenêtres des blocs d'une grille.
    pub(super) fn of(g: &Grid) -> Self {
        Self::new(g.bsx / g.c, g.bsy, g.ovx / g.c, g.ovy, g.c)
    }

    /// Les fenêtres de blocs de nx x ny pixels, qui se recouvrent de ox et de oy ; chaque poids se
    /// répète pour les `c` valeurs d'un pixel.
    fn new(nx: usize, ny: usize, ox: usize, oy: usize, c: usize) -> Self {
        let across = slopes(nx, ox).map(|slope| -> Vec<f32> {
            slope.iter().flat_map(|&x| std::iter::repeat_n(x, c)).collect()
        });
        let mut win = Vec::with_capacity(9);
        for down in slopes(ny, oy) {
            for across in &across {
                let mut window = Vec::with_capacity(down.len() * across.len());
                for y in &down {
                    window.extend(across.iter().map(|x| (y * x * 2048.0 + 0.5) as i32 as i16));
                }
                win.push(window);
            }
        }
        OverlapWindows { win }
    }

    /// Laquelle prend le i-ième de n blocs, sur un axe : la dernière (2), la première (0) ou celle du
    /// milieu (1). MVTools choisit ainsi celle des colonnes ; pour les rangées, il écrit
    /// (i + n - 3) / (n - 2), qui revient au même, sauf pour deux rangées, où il divise par zéro.
    #[inline(always)]
    pub(super) fn side(i: usize, n: usize) -> usize {
        if i == n - 1 { 2 } else { usize::from(i > 0) }
    }

    /// Le rang de la première fenêtre de la rangée de blocs `by`, sur `nby`.
    pub(super) fn row(&self, by: usize, nby: usize) -> usize {
        3 * Self::side(by, nby)
    }

    /// La fenêtre du bloc `bx`, sur `nbx`, dans la rangée de fenêtres `row`.
    #[inline(always)]
    fn get(&self, row: usize, bx: usize, nbx: usize) -> &[i16] {
        &self.win[row + Self::side(bx, nbx)]
    }
}

/// Une fenêtre sur un seul axe, pour des blocs de n pixels qui se recouvrent de o : celle du premier
/// bloc, qui ne fait que descendre, celle des blocs du milieu, et celle du dernier, qui ne fait que
/// monter.
fn slopes(n: usize, o: usize) -> [Vec<f32>; 3] {
    // Le cosf de la bibliothèque C varie d'un système à l'autre, et celui de la crate libm se trompe
    // parfois au dernier bit. Son cosinus en double, arrondi ensuite, est toujours juste.
    let cos2 = |i: usize| {
        let angle = (std::f64::consts::PI * (i as f64 - o as f64 + 0.5) / (o * 2) as f64) as f32;
        let cos = libm::cos(f64::from(angle)) as f32;
        cos * cos
    };
    // La montée, sur o pixels, puis la descente.
    let hill: Vec<f32> = (0..2 * o).map(cos2).collect();
    let window = |rises: bool, falls: bool| {
        let weight = |i: usize| match i {
            _ if falls && i >= n - o => hill[i + 2 * o - n],
            _ if rises && i < o => hill[i],
            _ => 1.0,
        };
        (0..n).map(weight).collect()
    };
    [window(false, true), window(true, true), window(true, false)]
}

/// Où un bloc s'ajoute : les sommes à partir de son coin, dont les lignes se suivent tous les `pitch`,
/// et la fenêtre qui le pondère.
pub(super) struct Target<'a, P: Pixel = u8> {
    pub(super) sums: &'a mut [P::Sum],
    pub(super) pitch: usize,
    pub(super) window: &'a [i16],
}

/// Un bloc, et ce qu'il pèse dans la moyenne, sur 256.
pub(super) type Weighted<'a, P = u8> = (Patch<'a, P>, u16);

/// Recompose un plan de luma (C = 1) ou les deux de la chroma (C = 2), entrelacés, dont
/// `block(bx, by, où)` ajoute chaque bloc aux sommes, multiplié par sa fenêtre. Ce qu'aucun bloc ne
/// couvre, à droite et en bas, vient de `src`.
///
/// MVTools additionne toute l'image avant de la convertir. Mais une ligne est complète dès que la
/// rangée suivante commence plus bas qu'elle : les sommes n'ont donc ici que la hauteur d'un bloc,
/// 22 Ko au lieu de 770 pour la luma de la cassette, et chaque ligne passe en pixels pendant qu'elle
/// est encore dans le cache.
pub(super) fn obmc_planes<P: Pixel, const C: usize>(
    src: [&Plane<P>; C],
    g: &Grid,
    mut block: impl FnMut(usize, usize, Target<P>),
) -> [Plane<P>; C] {
    let (w, h) = (src[0].w, src[0].h);
    let ((stepx, stepy), (pitch, rows)) = (g.steps(), g.covered());
    assert!(pitch.is_multiple_of(C) && pitch <= C * w && rows <= h);
    let windows = OverlapWindows::of(g);
    let mut sums = vec![P::Sum::default(); g.bsy * pitch];
    let mut line = vec![P::default(); pitch];
    let mut out = src.map(|p| P::pool().room(p.data.len()));
    for by in 0..g.nby {
        if by > 0 {
            // Les lignes que cette rangée partage avec la précédente remontent en tête.
            sums.copy_within(stepy * pitch.., 0);
            sums[g.ovy * pitch..].fill(P::Sum::default());
        }
        let row = windows.row(by, g.nby);
        for bx in 0..g.nbx {
            block(bx, by, Target { sums: &mut sums[bx * stepx..], pitch, window: windows.get(row, bx, g.nbx) });
        }
        let complete = if by + 1 == g.nby { g.bsy } else { stepy };
        for (sums, y) in sums.chunks_exact(pitch).take(complete).zip(by * stepy..) {
            to_pixels(&mut line, sums, g.depth);
            put_line(&line, src, y, &mut out);
        }
    }
    for (o, p) in out.iter_mut().zip(src) {
        o.extend_from_slice(&p.data[rows * w..]);
    }
    out.map(|data| Plane::from_vec(w, h, data))
}

/// Ajoute à chaque plan sa ligne y : ce qu'en donnent les blocs, `line`, puis la marge de droite, prise
/// à la source.
#[inline(always)]
pub(super) fn put_line<P: Pixel, const C: usize>(
    line: &[P],
    src: [&Plane<P>; C],
    y: usize,
    out: &mut [Vec<P>; C],
) {
    let n = line.len() / C;
    match &mut out[..] {
        [o] => o.extend_from_slice(line),
        [u, v] => deinterleave(line, grow(u, n), grow(v, n)),
        _ => unreachable!("un plan de luma, ou deux de chroma"),
    }
    for (o, p) in out.iter_mut().zip(src) {
        o.extend_from_slice(&p.row(y)[n..]);
    }
}

crate::simd::multiversion! {
    /// Les sommes d'une ligne ramenées à des pixels : (somme + 16) >> 5, bornée au blanc (ToPixels).
    /// Pour des octets, on peut arrêter l'addition à 65 535 : une somme si grande donne 255 de toute
    /// façon.
    fn to_pixels<P: Pixel>(out: &mut [P], sums: &[P::Sum], depth: Depth) {
        let white = P::Sum::new(P::depth(depth).peak() as u32);
        for (o, &sum) in out.iter_mut().zip(sums) {
            *o = P::new((sum.plus(16) >> 5).min(white).get() as i32);
        }
    }
}

/// Ajoute aux sommes un bloc de la taille donnée, multiplié par sa fenêtre : le premier bloc seul, de
/// poids 256, ou sa moyenne avec les autres. Les poids font 256 au total.
type AddBlock<P = u8> = fn(Target<P>, Weighted<P>, &[Weighted<P>], (usize, usize));

/// De quoi ajouter aux sommes les blocs d'une grille.
pub(super) struct Adder<P: Pixel> {
    size: (usize, usize),
    /// Le noyau du processeur, s'il traite des blocs de cette largeur. Il ne lit que des octets.
    kernel: Option<AddBlock<P>>,
    /// Pour `add_base`, la moyenne d'un bloc, et les sommes dont elle vient.
    mean: Vec<P>,
    sums: Vec<P::Sum>,
}

impl<P: Pixel> Adder<P> {
    pub(super) fn new(g: &Grid) -> Self {
        #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
        let kernel: Option<AddBlock> = if kernels::handles(g.bsx) { Some(kernels::add_block) } else { None };
        #[cfg(not(any(target_feature = "sse2", target_arch = "aarch64")))]
        let kernel: Option<AddBlock> = None;
        let area = g.bsx * g.bsy;
        Adder {
            size: (g.bsx, g.bsy),
            kernel: kernel.and_then(recast),
            mean: vec![P::default(); area],
            sums: vec![P::Sum::default(); area],
        }
    }

    /// Ajoute `own` seul, de poids 256, ou sa moyenne avec les `refs`.
    pub(super) fn add(&mut self, to: Target<P>, own: Weighted<P>, refs: &[Weighted<P>]) {
        match self.kernel {
            Some(add_block) => add_block(to, own, refs, self.size),
            None => add_base(to, own, refs, &mut self.mean, &mut self.sums, self.size.0),
        }
    }
}

crate::simd::multiversion! {
    /// `Adder::add` pour tout processeur et des blocs de toute largeur, `width`. Comme MVTools, on fait
    /// d'abord la moyenne du bloc, dans `mean`, et on ne l'ajoute qu'ensuite.
    fn add_base<P: Pixel>(
        to: Target<P>,
        own: Weighted<P>,
        refs: &[Weighted<P>],
        mean: &mut [P],
        sums: &mut [P::Sum],
        width: usize,
    ) {
        if refs.is_empty() {
            read_block(own.0, width, mean);
        } else {
            with_width!(width, average_blocks(mean, sums, own, refs, width));
        }
        with_width!(width, add_lines(to, mean, width));
    }
}

/// La moyenne d'un bloc et de ses références : (128 + Σ pixel · poids) >> 8. Pour des octets, la somme,
/// 65 408 au plus, tient sur 16 bits. N est la largeur du bloc quand elle est connue à la compilation, 0
/// sinon.
#[inline(always)]
fn average_blocks<P: Pixel, const N: usize>(
    out: &mut [P],
    sums: &mut [P::Sum],
    own: Weighted<P>,
    refs: &[Weighted<P>],
    width: usize,
) {
    let n = if N > 0 { N } else { width };
    let size = (n, out.len() / n);
    sums.fill(P::Sum::new(128));
    for &(block, weight) in std::iter::once(&own).chain(refs) {
        for (sums, line) in sums.chunks_exact_mut(n).zip(block.lines(size)) {
            for (sum, &pixel) in sums.iter_mut().zip(line) {
                *sum = P::Sum::new(sum.get() + pixel.int() as u32 * u32::from(weight));
            }
        }
    }
    for (o, &sum) in out.iter_mut().zip(sums.iter()) {
        *o = P::new((sum >> 8).get() as i32);
    }
}

/// Ajoute aux sommes un bloc entier, dont les lignes font `width` valeurs et se touchent. Chaque pixel y
/// entre multiplié par sa fenêtre : (pixel · fenêtre) >> 6 (OVERS).
#[inline(always)]
fn add_lines<P: Pixel, const N: usize>(to: Target<P>, pixels: &[P], width: usize) {
    let n = if N > 0 { N } else { width };
    let lines = pixels.chunks_exact(n).zip(to.window.chunks_exact(n));
    for (y, (pixels, window)) in lines.enumerate() {
        let sums = &mut to.sums[y * to.pitch..][..n];
        for ((sum, &pixel), &weight) in sums.iter_mut().zip(pixels).zip(window) {
            *sum = sum.plus((pixel.int() as u32 * u32::from(weight as u16)) >> 6);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvtools::degrain::normalise_weights;
    use crate::mvtools::planes::tests::random_pixels;
    use crate::test_util::Lcg;

    /// La fenêtre d'un bloc est celle que choisit MVTools : par colonnes, « la dernière, sinon la
    /// première ou celle du milieu » ; par rangées, une division entière, qui tombe sur zéro quand il y
    /// en a deux.
    #[test]
    fn window_side_matches_mvtools() {
        for n in (1..=1).chain(3..40i32) {
            for i in 0..n {
                let side = OverlapWindows::side(i as usize, n as usize) as i32;
                assert_eq!(side, (i + n - 3) / (n - 2), "rangée {i} sur {n}");
            }
        }
        assert_eq!([OverlapWindows::side(0, 2), OverlapWindows::side(1, 2)], [0, 2]);
    }

    /// Au milieu de la grille, un pixel est couvert par quatre blocs : leurs fenêtres y font ensemble
    /// 2048, à l'arrondi près.
    #[test]
    fn overlap_windows_sum_to_2048() {
        let middle = &OverlapWindows::new(16, 16, 8, 8, 1).win[4];
        let corners = [(0, 0), (0, 8), (8, 0), (8, 8)];
        for (y, x) in (8..16).flat_map(|y| (8..16).map(move |x| (y, x))) {
            let sum: i16 = corners.iter().map(|(up, left)| middle[(y - up) * 16 + x - left]).sum();
            assert!((sum - 2048).abs() <= 2, "{sum}");
        }
    }

    /// Chacune des 65 536 sommes possibles donne l'octet de MVTools, qui compte sur 32 bits.
    #[test]
    fn to_pixels_matches_mvtools() {
        let sums: Vec<u16> = (0..=65535u16).chain(0..13).collect();
        let mut out = vec![0u8; sums.len()];
        to_pixels(&mut out, &sums, Depth::EIGHT);
        for (&o, &sum) in out.iter().zip(&sums) {
            assert_eq!(o, ((u32::from(sum) + 16) >> 5).min(255) as u8, "{sum}");
        }
    }

    /// L'assemblage par blocs tel que MVTools le fait : les sommes de toute l'image, puis leur
    /// conversion en pixels.
    fn obmc_whole<'a, P: Pixel>(src: &Plane<P>, g: &Grid, block: impl Fn(usize, usize) -> &'a [P]) -> Plane<P> {
        let ((stepx, stepy), (pitch, rows)) = (g.steps(), g.covered());
        let windows = OverlapWindows::of(g);
        let mut sums = vec![0i32; pitch * rows];
        for (by, bx) in (0..g.nby).flat_map(|by| (0..g.nbx).map(move |bx| (by, bx))) {
            let window = windows.get(windows.row(by, g.nby), bx, g.nbx);
            for (i, (&pixel, &weight)) in block(bx, by).iter().zip(window).enumerate() {
                let place = (by * stepy + i / g.bsx) * pitch + bx * stepx + i % g.bsx;
                sums[place] += (pixel.int() * i32::from(weight)) >> 6;
            }
        }
        Plane::from_rows(src.w, src.h, |y, out| {
            out.copy_from_slice(src.row(y));
            if y < rows {
                for (o, &sum) in out.iter_mut().zip(&sums[y * pitch..][..pitch]) {
                    *o = P::new(((sum + 16) >> 5).min(g.depth.peak()));
                }
            }
        })
    }

    /// Les sommes de la hauteur d'un bloc rendent l'image que MVTools tire de celles de l'image
    /// entière, que les blocs la couvrent jusqu'au bord ou non.
    #[test]
    fn obmc_rows_match_whole_image() {
        obmc_rows_match_whole_image_on::<u8>(8);
        obmc_rows_match_whole_image_on::<u16>(10);
        obmc_rows_match_whole_image_on::<u16>(16);
    }

    fn obmc_rows_match_whole_image_on<P: Pixel>(bits: u32) {
        let (mut rng, depth) = (Lcg(99), Depth::new(bits).unwrap());
        let blocks = [
            (8, 8, 4, 4),
            (16, 16, 8, 8),
            (4, 4, 2, 2),
            (8, 4, 4, 2),
            (16, 8, 8, 4),
            (8, 8, 0, 0),
            (32, 32, 16, 16),
            (2, 2, 1, 1),
            (12, 12, 6, 6),
        ];
        let images = [(3, 3, 0, 0), (5, 3, 0, 0), (4, 5, 3, 2), (3, 7, 1, 5), (1, 1, 0, 1), (4, 1, 2, 3), (2, 2, 0, 0)];
        for ((bsx, bsy, ovx, ovy), (nbx, nby, right, below)) in blocks.iter().flat_map(|&b| images.map(|i| (b, i))) {
            let g = Grid { nbx, nby, bsx, bsy, ovx, ovy, c: 1, step: 0, xsub: 0, ysub: 0, depth };
            let (w, h) = (g.covered().0 + right, g.covered().1 + below);
            let src: Plane<P> = Plane::from_vec(w, h, random_pixels(w * h, depth, &mut rng));
            let pixels: Vec<P> = random_pixels(nbx * nby * bsx * bsy, depth, &mut rng);
            let block = |bx: usize, by: usize| &pixels[(by * nbx + bx) * bsx * bsy..][..bsx * bsy];
            let mut blocks = Adder::new(&g);
            let packed = |bx, by| (Patch::packed(block(bx, by), bsx), 256);
            let [out] = obmc_planes([&src], &g, |bx, by, to| blocks.add(to, packed(bx, by), &[]));
            let what = format!("{bsx}x{bsy}, recouvrement {ovx}x{ovy}, {nbx}x{nby} blocs, {bits} bits");
            assert!(out == obmc_whole(&src, &g, block), "{what}");
        }
    }

    #[test]
    fn blocks_match_mvtools() {
        #[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
        matches_mvtools::<u8>(8, kernels::handles, kernels::add_block);
        matches_mvtools::<u8>(8, |_| true, by_base);
        matches_mvtools::<u16>(10, |_| true, by_base);
        matches_mvtools::<u16>(16, |_| true, by_base);
    }

    fn by_base<P: Pixel>(to: Target<P>, own: Weighted<P>, refs: &[Weighted<P>], (w, h): (usize, usize)) {
        add_base(to, own, refs, &mut vec![P::default(); w * h], &mut vec![P::Sum::default(); w * h], w);
    }

    /// Un bloc ajouté par `add` vaut celui que moyenne puis pondère MVTools : toutes les largeurs que
    /// `handles` accepte, de zéro à six références, des poids nuls, extrêmes ou quelconques, des pixels
    /// tout blancs et des sommes près de saturer.
    pub(super) fn matches_mvtools<P: Pixel>(bits: u32, handles: fn(usize) -> bool, add: AddBlock<P>) {
        let sizes = [(4, 4), (4, 7), (8, 1), (8, 4), (8, 8), (16, 16), (24, 5), (32, 16), (32, 32), (64, 64)];
        let mut rng = Lcg(91);
        for size in sizes.into_iter().filter(|&(w, _)| handles(w)) {
            for refs in 0..=6 {
                for white in [false, true] {
                    matches_on(add, size, refs, white, Depth::new(bits).unwrap(), &mut rng);
                }
            }
        }
    }

    fn matches_on<P: Pixel>(
        add: AddBlock<P>,
        (w, h): (usize, usize),
        refs: usize,
        white: bool,
        depth: Depth,
        rng: &mut Lcg,
    ) {
        // Le dernier pixel de chaque plan est le dernier du bloc : une lecture de trop se verrait à la
        // vérification des bornes.
        let start = rng.below(20) as usize;
        let planes: Vec<(Vec<P>, usize)> = (0..=refs)
            .map(|_| {
                let pitch = w + rng.below(40) as usize;
                let n = start + (h - 1) * pitch + w;
                (if white { vec![P::new(depth.peak()); n] } else { random_pixels(n, depth, rng) }, pitch)
            })
            .collect();
        let raw: Vec<i32> = (0..refs).map(|_| [0, 1, 2, 90, 200, 256][rng.below(6) as usize]).collect();
        let mut weights = vec![0u16; refs + 1];
        normalise_weights(&raw, &mut weights);
        let blocks = planes.iter().zip(&weights);
        let blocks: Vec<Weighted<P>> =
            blocks.map(|((plane, pitch), &weight)| (Patch { plane, start, pitch: *pitch }, weight)).collect();
        // Comme `degrain_blocks` : une référence de poids nul ne se lit pas.
        let used: Vec<Weighted<P>> = blocks[1..].iter().copied().filter(|&(_, weight)| weight > 0).collect();

        let window: Vec<i16> =
            (0..w * h).map(|_| if rng.below(3) == 0 { 2048 } else { rng.below(2049) as i16 }).collect();
        let pitch = w + rng.below(9) as usize;
        let near_the_top = |rng: &mut Lcg| if rng.below(4) == 0 { 65_535 - rng.below(9000) } else { rng.below(60_000) };
        let sums: Vec<P::Sum> = (0..(h - 1) * pitch + w).map(|_| P::Sum::new(near_the_top(rng) as u32)).collect();

        let (mut got, mut want) = (sums.clone(), sums);
        add(Target { sums: &mut got, pitch, window: &window }, blocks[0], &used, (w, h));
        for (i, &over) in window.iter().enumerate() {
            let (x, y) = (i % w, i / w);
            let term = |&(block, weight): &Weighted<P>| block.line(y, w)[x].int() * i32::from(weight);
            let mean = (128 + term(&blocks[0]) + used.iter().map(term).sum::<i32>()) >> 8;
            let sum = &mut want[y * pitch + x];
            *sum = sum.plus(((mean * i32::from(over)) >> 6) as u32);
        }
        assert!(got == want, "bloc de {w}x{h}, poids {weights:?}, blanc {white}, {depth:?}");
    }
}
