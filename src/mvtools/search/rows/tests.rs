//! La recherche par rangées rend-elle, bloc pour bloc, les vecteurs et les SAD de `search_block` ?
//!
//! Les images sont faites pour la prendre en défaut : du mouvement, du bruit, et des motifs où
//! beaucoup de vecteurs se valent. Comme un bloc difficile est rendu à `search_block`, un essai où ils
//! le seraient tous ne prouverait rien : `QUICK` compte ceux que la rangée a menés jusqu'au bout.

use super::kernels;
use crate::mvtools::analyse::descend;
use crate::mvtools::search::cost::Window;
use crate::mvtools::search::{LevelSearch, Rules};
use crate::mvtools::{AnalyseParams, Blocks, Mv, Search, SubPixel, Super, VectorField, analyse_levels};
use crate::pixel::{Depth, Pixel};
use crate::plane::Plane;
use std::cell::Cell;
use std::iter::once;

thread_local! {
    /// Les blocs que la rangée a menés jusqu'au bout.
    pub(super) static QUICK: Cell<usize> = const { Cell::new(0) };
}

/// Une image d'essai : sa largeur, sa hauteur, son rang, 0 ou 1, et une graine. Elle est sur 8 bits, et
/// [`supers`] la porte à une autre profondeur, où le blanc reste le blanc.
type Image = fn(usize, usize, usize, usize) -> Plane;

/// Six cases, qui cherchent chacune une difficulté : une texture qui glisse, un aplat où tous les
/// vecteurs se valent, du bruit neuf à chaque image, un damier qui s'inverse, une texture bruitée qui
/// glisse autrement, et une case qui passe du noir au blanc, où la SAD est la plus grande possible.
fn patchwork(w: usize, h: usize, n: usize, seed: usize) -> Plane {
    let slide = |x: usize, y: usize, dx: usize, dy: usize| texture(x + dx * n, y + dy * n, seed);
    Plane::from_rows(w, h, |y, row: &mut [u8]| {
        for (x, p) in row.iter_mut().enumerate() {
            *p = match (3 * x / w, 2 * y / h) {
                (0, 0) => slide(x, y, 5, 3),
                (1, 0) => 90,
                (2, 0) => hash(x, y, seed + n) % 256,
                (0, _) => 255 * ((x + y + n) % 2),
                (1, _) => slide(x, y, 0, 2) * 7 / 8 + hash(x, y, seed + n) % 32,
                _ => 255 * n,
            } as u8;
        }
    })
}

/// Une trame de période 4, et 2 dans la moitié droite, que chaque case de 40 pixels décale à sa façon
/// dans l'image 1. Des vecteurs opposés y donnent la même SAD : seul leur rang les départage.
fn woven(w: usize, h: usize, n: usize, seed: usize) -> Plane {
    Plane::from_rows(w, h, |y, row: &mut [u8]| {
        for (x, p) in row.iter_mut().enumerate() {
            let (cell, period) = (hash(x / 40, y / 40, seed), if x < w / 2 { 4 } else { 2 });
            let (dx, dy) = (n * (cell % 4), n * (cell / 4 % 4));
            *p = (hash((x + dx) % period, (y + dy) % period, seed) % 256) as u8;
        }
    })
}

/// Un dégradé qui s'éclaircit vers le bas et la droite, plus sombre partout dans l'image 1 que dans
/// l'image 0.
fn ramp(w: usize, h: usize, n: usize, _: usize) -> Plane {
    Plane::from_rows(w, h, |y, row: &mut [u8]| {
        for (x, p) in row.iter_mut().enumerate() {
            *p = (128 * (1 - n) + 60 * x / w + 60 * y / h) as u8;
        }
    })
}

/// Une texture douce : des valeurs au hasard tous les 8 pixels, et des droites entre elles.
fn texture(x: usize, y: usize, seed: usize) -> usize {
    let at = |i: usize, j: usize| hash(x / 8 + i, y / 8 + j, seed) % 256;
    let (u, v) = (x % 8, y % 8);
    ((at(0, 0) * (8 - u) + at(1, 0) * u) * (8 - v) + (at(0, 1) * (8 - u) + at(1, 1) * u) * v) / 64
}

/// Un nombre tiré du point et de la graine, toujours le même.
fn hash(x: usize, y: usize, seed: usize) -> usize {
    let mix = |v: usize, by: u32| (v as u32).wrapping_mul(by);
    let v = mix(x, 0x9e37_79b1) ^ mix(y, 0x85eb_ca77) ^ mix(seed, 0xc2b2_ae3d);
    let v = (v ^ (v >> 15)).wrapping_mul(0x2545_f491);
    (v ^ (v >> 13)) as usize
}

/// Les réductions de la chroma, ou rien si la recherche s'en passe.
type Chroma = Option<(usize, usize)>;
const CHROMAS: [Chroma; 4] = [None, Some((2, 2)), Some((2, 1)), Some((1, 1))];

/// Les super clips des images 0 et 1, sur `bits` bits.
fn supers<P: Pixel>(
    bits: u32,
    image: Image,
    (w, h): (usize, usize),
    pel: usize,
    levels: usize,
    chroma: Chroma,
    seed: usize,
) -> [Super<P>; 2] {
    let ((xr, yr), depth) = (chroma.unwrap_or((1, 1)), Depth::new(bits).unwrap());
    let deep = |plane: Plane| -> Plane<P> {
        Plane::from_rows(plane.w, plane.h, |y, row| {
            row.iter_mut().zip(plane.row(y)).for_each(|(p, v)| *p = P::new(v.int() * depth.peak() / 255));
        })
    };
    [0, 1].map(|n| {
        let mut planes = vec![deep(image(w, h, n, 1 + 10 * seed))];
        if chroma.is_some() {
            planes.extend([2, 3].map(|k| deep(image(w / xr, h / yr, n, k + 10 * seed))));
        }
        Super::new(&planes, SubPixel::wiener(pel), levels, 16, (xr, yr), depth)
    })
}

/// Les vecteurs que donnent les rangées à tous les niveaux, une fois vérifié que ce sont ceux des
/// blocs cherchés un à un.
fn searched<P: Pixel>(sup: &[Super<P>; 2], prm: &AnalyseParams, what: &str) -> VectorField {
    QUICK.set(0);
    let [rows, blocks] = [true, false].map(|by_rows| descend(&sup[0], &sup[1], prm, by_rows));
    let wanted = once(&blocks.mv).chain(&blocks.coarser);
    for (level, (got, want)) in once(&rows.mv).chain(&rows.coarser).zip(wanted).enumerate() {
        if let Some(i) = (0..want.len()).find(|&i| got[i] != want[i]) {
            panic!("{what} : niveau {level}, bloc {i}, {:?} au lieu de {:?}", got[i], want[i]);
        }
    }
    rows
}

/// Toute la recherche : chaque taille de bloc, chaque format de chroma, chaque précision, chaque
/// motif, et des réglages qui poussent les pénalités, l'éloignement et la recherche élargie à leurs
/// limites.
#[test]
fn rows_match_blocks() {
    rows_match_blocks_on::<u8>(8);
}

/// Sur 10 bits, les écarts d'un bloc de 16 s'ajoutent sur 16 bits, et ceux d'un bloc de 32 avec toute sa
/// chroma n'y tiendraient pas.
#[test]
fn rows_match_blocks_of_words() {
    rows_match_blocks_on::<u16>(10);
    rows_match_blocks_on::<u16>(16);
}

fn rows_match_blocks_on<P: Pixel>(bits: u32) {
    if !kernels::available() {
        return;
    }
    let tweaks: [fn(&mut AnalyseParams); 8] = [
        |_| {},
        |p| p.meander = false,
        |p| (p.lambda, p.pnew, p.pzero) = (0, 0, 0),
        |p| (p.lambda, p.plevel, p.lsad) = (p.lambda * 40, 2, 100_000),
        |p| (p.pnew, p.pzero, p.pglobal) = (255, 255, 255),
        |p| (p.badsad, p.badrange) = (200, -3),
        |p| (p.global, p.badsad) = (false, 1500),
        |p| (p.search_coarse, p.search_param) = (Search::Hex2, 3),
    ];
    let searches = [(Search::Hex2, 2), (Search::Hex2, 1), (Search::Exhaustive, 1), (Search::Exhaustive, 2)];
    let (mut quick, mut blocks, mut turn) = (0, 0, 0);
    for (blk, overlap, w, h) in [(16, 8, 240, 176), (16, 0, 208, 160), (16, 4, 216, 152), (32, 16, 336, 256)] {
        let levels = analyse_levels(w, h, blk, overlap);
        for (chroma, pel) in CHROMAS.iter().flat_map(|&chroma| [(chroma, 1), (chroma, 2)]) {
            for (search, radius) in searches {
                for tweak in [0, 1 + turn % (tweaks.len() - 1)] {
                    let mut prm = AnalyseParams::qtgmc(blk, overlap, 2, radius, chroma.is_some());
                    prm.search = search;
                    tweaks[tweak](&mut prm);
                    let blocks_of = format!("blocs {blk} recouverts de {overlap}, chroma {chroma:?}, pel {pel}");
                    let what = format!("{bits} bits, {blocks_of}, {search:?} {radius}, réglage {tweak}");
                    let sup = supers::<P>(bits, patchwork, (w, h), pel, levels, chroma, turn);
                    let field = searched(&sup, &prm, &what);
                    // La rangée doit faire l'essentiel, sauf au demi-pixel, où elle ne sait pas faire
                    // deux tours de carré.
                    let entire = field.mv.len();
                    let least = if (pel, search, radius) == (2, Search::Exhaustive, 2) { 0 } else { entire / 4 };
                    let led = QUICK.get();
                    assert!(tweak != 0 || led > least, "{what} : {led} blocs par rangées sur {entire}");
                    quick += led;
                    blocks += entire + field.coarser.iter().map(Vec::len).sum::<usize>();
                    turn += 1;
                }
            }
        }
    }
    assert!(quick * 2 > blocks, "{bits} bits : {quick} blocs par rangées sur {blocks}");
}

/// Toute la recherche sur la trame : de vecteurs qui se valent, le premier essayé doit l'emporter,
/// dans chaque lot.
#[test]
fn rows_match_blocks_on_ties() {
    rows_match_blocks_on_ties_of::<u8>(8);
    rows_match_blocks_on_ties_of::<u16>(16);
}

fn rows_match_blocks_on_ties_of<P: Pixel>(bits: u32) {
    if !kernels::available() {
        return;
    }
    let (w, h, blk, overlap) = (240, 176, 16, 8);
    for (chroma, pel) in CHROMAS.iter().flat_map(|&chroma| [(chroma, 1), (chroma, 2)]) {
        for seed in 0..4 {
            let sup = supers::<P>(bits, woven, (w, h), pel, analyse_levels(w, h, blk, overlap), chroma, seed);
            for (search, radius) in [(Search::Hex2, 2), (Search::Hex2, 1), (Search::Exhaustive, 2)] {
                for lambda in [0, 400] {
                    let mut prm = AnalyseParams::qtgmc(blk, overlap, 2, radius, chroma.is_some());
                    (prm.search, prm.lambda) = (search, lambda);
                    let how = format!("{search:?} {radius}, lambda {lambda}");
                    searched(&sup, &prm, &format!("{bits} bits, chroma {chroma:?}, pel {pel}, {how}, trame {seed}"));
                }
            }
        }
    }
}

/// Un seul niveau, cherché des deux façons en partant des vecteurs `predicted` et du mouvement
/// d'ensemble `global`. Rend les vecteurs trouvés, et combien la rangée en a mené.
fn level_searched<P: Pixel>(
    [src, refp]: [&Super<P>; 2],
    level: usize,
    blocks: Blocks,
    rules: &Rules,
    global: Mv,
    predicted: &[Mv],
    what: &str,
) -> (Vec<Mv>, usize) {
    QUICK.set(0);
    let [rows, one_by_one] = [true, false].map(|by_rows| {
        let start = Some(predicted.to_vec());
        let mut search = LevelSearch::new(src, refp, level, blocks, rules.clone(), global, start);
        search.run(by_rows);
        (search.vectors, search.global, search.bad_blocks)
    });
    assert!(rows == one_by_one, "{what}");
    (rows.0, QUICK.get())
}

/// Un seul niveau, en partant de vecteurs tirés au hasard, plus loin les uns des autres qu'aucune
/// recherche ne les mènerait : hors de la fenêtre, au-delà de 16 bits, ou à des distances dont le
/// carré, multiplié par lambda, fait un multiple de 2^32, que 32 bits prendraient pour zéro.
#[test]
fn rows_match_blocks_from_any_vectors() {
    rows_match_blocks_from_any_vectors_of::<u8>(8);
    rows_match_blocks_from_any_vectors_of::<u16>(16);
}

fn rows_match_blocks_from_any_vectors_of<P: Pixel>(bits: u32) {
    if !kernels::available() {
        return;
    }
    let (w, h, blk, overlap, depth) = (240, 176, 16, 8, Depth::new(bits).unwrap());
    let (mut turn, mut quick, mut total) = (0, 0, 0);
    let images = [patchwork as Image, woven];
    for (chroma, image) in CHROMAS.iter().flat_map(|&chroma| images.map(|image| (chroma, image))) {
        for (level, pel) in [(0, 1), (0, 2), (1, 1)] {
            let [src, refp] = &supers::<P>(bits, image, (w, h), pel, level + 1, chroma, level + pel);
            let blocks = Blocks::new(w >> level, h >> level, blk, overlap);
            for (search, radius) in [(Search::Hex2, 2), (Search::Hex2, 1), (Search::Exhaustive, 2)] {
                // Des multiples de `unit`, jusqu'à `range` fois, et une SAD de départ, inférieure sur 8 bits
                // à `sad`, qui allège lambda.
                for (unit, range, sad) in
                    [(64, 4, 1), (1, 3, 5000), (4, 6, 5000), (1, 600, 60_000), (1, 100_000, 60_000)]
                {
                    for lambda in [0, 400, 1 << 18, (1 << 20) - 1] {
                        turn += 1;
                        let vector = |i: usize| {
                            let at = |k| unit * ((hash(i, k, turn) % (2 * range + 1)) as i32 - range as i32);
                            let sad = (hash(i, 2, turn) % sad) as i64 * i64::from(depth.scale(1));
                            Mv { x: at(0), y: at(1), sad }
                        };
                        let predicted: Vec<Mv> = (0..blocks.count()).map(vector).collect();
                        let mut prm = AnalyseParams::qtgmc(blk, overlap, radius, radius, chroma.is_some());
                        prm.search = search;
                        let lambda = lambda * (pel * pel) as i32;
                        let rules = Rules { chroma, lambda, ..prm.rules(0, pel, depth) };
                        let what = format!(
                            "{bits} bits, chroma {chroma:?}, niveau {level}, pel {pel}, {search:?} {radius}, \
                             lambda {lambda}, vecteurs jusqu'à {range} fois {unit}"
                        );
                        let global = vector(blocks.count());
                        quick += level_searched([src, refp], level, blocks, &rules, global, &predicted, &what).1;
                        total += blocks.count();
                    }
                }
            }
        }
    }
    assert!(quick * 3 > total, "{bits} bits : {quick} blocs par rangées sur {total}");
}

/// Un bloc seul, parti de quelques pas du bord de sa fenêtre, et que le dégradé attire au-delà : vers
/// le bas et la droite quand l'autre image est plus sombre, vers le haut et la gauche quand elle est
/// plus claire. La rangée doit le rendre dès qu'un de ses points sortirait, et pas avant.
#[test]
fn rows_match_blocks_at_window_edges() {
    rows_match_blocks_at_window_edges_of::<u8>(8);
    rows_match_blocks_at_window_edges_of::<u16>(16);
}

fn rows_match_blocks_at_window_edges_of<P: Pixel>(bits: u32) {
    if !kernels::available() {
        return;
    }
    let blocks = Blocks { nbx: 1, nby: 1, blk: 16, step: 8 };
    for (chroma, (level, pel)) in CHROMAS.iter().flat_map(|&c| [(0, 1), (0, 2), (1, 1)].map(|l| (c, l))) {
        let [bright, dark] = &supers::<P>(bits, ramp, (240, 176), pel, level + 1, chroma, 0);
        for (search, radius, reach) in [(Search::Hex2, 2, 3), (Search::Hex2, 1, 1), (Search::Exhaustive, 2, 2)] {
            let mut prm = AnalyseParams::qtgmc(16, 8, radius, radius, chroma.is_some());
            prm.search = search;
            let rules = Rules { chroma, ..prm.rules(0, pel, Depth::new(bits).unwrap()) };
            for (darker, x, y) in (0..128).map(|i| (i < 64, i % 8, i / 8 % 8)) {
                let [src, refp] = if darker { [bright, dark] } else { [dark, bright] };
                let window = Window::new(&src.levels[level].luma, level, blocks, 0, 0);
                let start = if darker {
                    Mv { x: window.x[1] - x, y: window.y[1] - y, sad: 0 }
                } else {
                    Mv { x: window.x[0] + x, y: window.y[0] + y, sad: 0 }
                };
                let what = format!(
                    "{bits} bits, chroma {chroma:?}, niveau {level}, pel {pel}, {search:?} {radius}, \
                     à {x} et {y} pas du bord, vers plus sombre : {darker}"
                );
                let global = Mv::default();
                let (_, led) = level_searched([src, refp], level, blocks, &rules, global, &[start], &what);
                let inside = x >= reach && y >= reach && (pel, search) != (2, Search::Exhaustive);
                assert_eq!(led, usize::from(inside), "{what}");
            }
        }
    }
}
