//! Ce qu'un niveau de la pyramide apprend au suivant, dont l'image est deux fois plus grande : où
//! chercher chaque bloc, et de combien toute l'image a bougé.
//!
//! Au-dessous de l'image entière, un vecteur compte toujours en pixels entiers.

use crate::mvtools::vectors::{Blocks, Mv};
use crate::pool::new_block;

/// Le mouvement de toute l'image, tel qu'on le voit au niveau précédent
/// (pobEstimateGlobalMVDoubled) : la moyenne des vecteurs voisins du plus fréquent, doublée, puis
/// comptée en fractions de pixel, `pel` par pixel.
pub(in crate::mvtools) fn global_motion(vectors: &[Mv], pel: usize) -> Mv {
    let (cx, cy) = (most_frequent(vectors, |v| v.x), most_frequent(vectors, |v| v.y));
    let (mut x, mut y, mut n) = (0, 0, 0);
    for v in vectors {
        if (v.x - cx).abs() < 6 && (v.y - cy).abs() < 6 {
            (x, y, n) = (x + v.x, y + v.y, n + 1);
        }
    }
    let (x, y) = if n > 0 { (2 * x / n, 2 * y / n) } else { (2 * cx, 2 * cy) };
    Mv { x: x * pel as i32, y: y * pel as i32, sad: 0 }
}

/// La valeur la plus fréquente d'une coordonnée, la plus petite à égalité. MVTools ne regarde que
/// celles de -8192 à 8191.
///
/// Il les compte dans un tableau qui couvre toute cette étendue, et qu'il faut vider à chaque
/// niveau ; l'étendue des vecteurs suffit.
fn most_frequent(vectors: &[Mv], coordinate: fn(&Mv) -> i32) -> i32 {
    let values = || vectors.iter().map(coordinate).filter(|v| (-8192..8192).contains(v));
    let (least, most) = values().fold((8191, -8192), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let mut times = vec![0u32; (most - least + 1).max(1) as usize];
    values().for_each(|v| times[(v - least) as usize] += 1);
    let highest = times.iter().copied().max().unwrap_or(0);
    least + times.iter().position(|&n| n == highest).unwrap_or(0) as i32
}

/// Les vecteurs des blocs `fine`, prédits par ceux du niveau précédent, dont les blocs `coarse`
/// couvrent chacun quatre fois plus d'image (pobInterpolatePrediction). `pel` dit en combien de parts
/// ils divisent un pixel.
///
/// Chacun mêle quatre vecteurs : celui du bloc grossier où il se trouve, ceux des voisins de ce bloc
/// en x et en y, et celui de la diagonale. Leurs poids sont le produit d'un poids en x par un poids
/// en y, et il revient au même de mêler d'abord les rangées, puis les colonnes.
pub(in crate::mvtools) fn from_coarser(vectors: &[Mv], coarse: Blocks, fine: Blocks, pel: usize) -> Vec<Mv> {
    let step = fine.step as i64;
    if fine.step == fine.blk {
        // Sans recouvrement, des poids de 9, 3, 3 et 1.
        mix(vectors, coarse, fine, pel, 1, |v| v)
    } else if 2 * fine.step == fine.blk && fine.step.is_power_of_two() {
        // Au recouvrement de moitié, celui de QTGMC, tous les poids sont des multiples du bloc : la
        // division par le carré du pas tombe juste.
        let bits = 2 * fine.step.trailing_zeros();
        mix(vectors, coarse, fine, pel, step, |v| v >> bits)
    } else {
        // Ailleurs, MVTools multiplie par l'inverse arrondi du carré du pas.
        let inverse = 1.0 / (step * step) as f64;
        mix(vectors, coarse, fine, pel, step, |v| (v as f64 * inverse) as i64)
    }
}

/// Sur un axe, les deux blocs grossiers dont un bloc tient son vecteur : le sien, et son voisin de
/// ce côté-là, ou lui-même au bord.
struct Pair {
    own: usize,
    other: usize,
    weights: [i64; 2],
    edge: bool,
}

/// Les poids de chaque axe ont pour somme quatre fois `unit` ; `rescale` ramène leurs produits à
/// 16 fois un vecteur.
fn mix(vectors: &[Mv], coarse: Blocks, fine: Blocks, pel: usize, unit: i64, rescale: impl Fn(i64) -> i64) -> Vec<Mv> {
    let (blk, overlap) = (fine.blk as i64, (fine.blk - fine.step) as i64);
    let (odd, even) = if overlap == 0 { (3, 3) } else { (3 * blk - 2 * overlap, 3 * blk - 4 * overlap) };
    let pair = |rank: usize, count: usize| {
        let rank = rank.min(2 * count - 1);
        let (own, edge) = (rank / 2, rank == 0 || rank == 2 * count - 1);
        let (other, weight) = if rank % 2 == 1 { (own + 1, odd) } else { (own.wrapping_sub(1), even) };
        Pair { own, other: if edge { own } else { other }, weights: [weight, 4 * unit - weight], edge }
    };
    let columns: Vec<Pair> = (0..fine.nbx).map(|bx| pair(bx, coarse.nbx)).collect();
    // Un vecteur double d'un niveau au suivant, et se compte en `pel` parts : 16 / 2 / pel.
    let bits = 3 - pel.trailing_zeros();
    let round = if overlap == 0 { 8 } else { 0 };

    let mut mixed = vec![[0i64; 3]; coarse.nbx];
    let mut out = new_block(fine.count());
    for by in 0..fine.nby {
        let row = pair(by, coarse.nby);
        // Sur la première et la dernière rangée, MVTools donne au voisin en x les poids de l'axe y.
        let [w1, w2] = if row.edge { [4 * unit, 0] } else { row.weights };
        let (own, other) = (&vectors[row.own * coarse.nbx..], &vectors[row.other * coarse.nbx..]);
        for ((m, a), b) in mixed.iter_mut().zip(own).zip(other) {
            let mix = |a: i64, b: i64| w1 * a + w2 * b;
            *m = [mix(a.x.into(), b.x.into()), mix(a.y.into(), b.y.into()), mix(a.sad, b.sad)];
        }
        out.extend(columns.iter().map(|column| {
            let [w1, w2] = if row.edge { row.weights } else { column.weights };
            let (a, b) = (&mixed[column.own], &mixed[column.other]);
            let [x, y, sad] = std::array::from_fn(|i| rescale(w1 * a[i] + w2 * b[i]));
            Mv { x: x as i32 >> bits, y: y as i32 >> bits, sad: (sad + round) >> 4 }
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvtools::vectors::tests::random_vectors;
    use crate::test_util::Lcg;

    /// pobInterpolatePrediction mot pour mot, comme référence : les quatre vecteurs de chaque bloc et
    /// leurs quatre poids.
    fn from_coarser_naive(vectors: &[Mv], coarse: Blocks, fine: Blocks, pel: usize) -> Vec<Mv> {
        let (bs, ov) = (fine.blk as i64, (fine.blk - fine.step) as i64);
        let norm = 3 - pel.ilog2();
        let scale = 1.0 / ((bs - ov) * (bs - ov)) as f64;
        let weights = |off: i32| {
            let w = if off > 0 { bs * 3 - ov * 2 } else { bs * 3 - ov * 4 };
            (w, (bs - ov) * 4 - w)
        };
        let (cnx, cny) = (coarse.nbx as i32, coarse.nby as i32);
        let at = |i: i32, j: i32| vectors[(i + j * cnx) as usize];
        let mut out = Vec::new();
        for l in 0..fine.nby as i32 {
            for k in 0..fine.nbx as i32 {
                let (i, j) = (k.min(2 * cnx - 1), l.min(2 * cny - 1));
                let (offx, offy) = (-1 + 2 * (i % 2), -1 + 2 * (j % 2));
                let v1 = at(i / 2, j / 2);
                let (v2, v3, v4) = match (i == 0 || i >= 2 * cnx - 1, j == 0 || j >= 2 * cny - 1) {
                    (true, true) => (v1, v1, v1),
                    (true, false) => (v1, at(i / 2, j / 2 + offy), at(i / 2, j / 2 + offy)),
                    (false, true) => (v1, at(i / 2 + offx, j / 2), at(i / 2 + offx, j / 2)),
                    (false, false) => {
                        (at(i / 2 + offx, j / 2), at(i / 2, j / 2 + offy), at(i / 2 + offx, j / 2 + offy))
                    }
                };
                let mix = |get: &dyn Fn(&Mv) -> i64, round: i64| {
                    let [a, b, c, d] = [&v1, &v2, &v3, &v4].map(get);
                    if ov == 0 {
                        return 9 * a + 3 * b + 3 * c + d + round;
                    }
                    let ((ax1, ax2), (ay1, ay2)) = (weights(offx), weights(offy));
                    ((ax1 * ay1 * a + ax2 * ay1 * b + ax1 * ay2 * c + ax2 * ay2 * d) as f64 * scale) as i64
                };
                let (x, y) = (mix(&|v| i64::from(v.x), 0) as i32, mix(&|v| i64::from(v.y), 0) as i32);
                out.push(Mv { x: x >> norm, y: y >> norm, sad: mix(&|v| v.sad, 8) >> 4 });
            }
        }
        out
    }

    /// La prédiction, rangées puis colonnes, rend celle de MVTools : recouvrements nul, de moitié et
    /// autres, toutes précisions, et niveaux grossiers d'un seul bloc ou trop petits d'un.
    #[test]
    fn prediction_matches_mvtools() {
        let mut rng = Lcg(23);
        for (blk, step) in [(16, 16), (16, 8), (16, 12), (32, 16), (32, 24), (12, 12), (8, 4)] {
            for (fine, coarse) in [
                ((20, 13), (10, 6)),
                ((21, 12), (10, 6)),
                ((3, 3), (1, 1)),
                ((2, 5), (1, 2)),
                ((9, 2), (4, 1)),
                ((1, 1), (1, 1)),
            ] {
                let [fine, coarse] = [fine, coarse].map(|(nbx, nby)| Blocks { nbx, nby, blk, step });
                for pel in [1, 2, 4] {
                    let vectors = random_vectors(coarse.count(), 3000, &mut rng);
                    let got = from_coarser(&vectors, coarse, fine, pel);
                    let want = from_coarser_naive(&vectors, coarse, fine, pel);
                    assert_eq!(got, want, "{fine:?} de {coarse:?}, pel {pel}");
                }
            }
        }
    }

    /// Le mouvement d'ensemble tiré d'un compte sur l'étendue des vecteurs est celui que MVTools tire
    /// d'un histogramme de toute l'étendue permise : même valeur la plus fréquente, la plus petite à
    /// égalité.
    #[test]
    fn global_motion_matches_mvtools() {
        let mut rng = Lcg(29);
        for range in [2, 9, 40, 4000, 9000] {
            for n in [1, 2, 7, 60, 900] {
                let vectors = random_vectors(n, range, &mut rng);
                let mode = |get: fn(&Mv) -> i32| {
                    let mut freq = vec![0; 16384];
                    let ranks = vectors.iter().map(|v| get(v) + 8192).filter(|i| (0..16384).contains(i));
                    ranks.for_each(|i| freq[i as usize] += 1);
                    let used = |i: &usize| freq[*i] > 0;
                    let (lo, hi) = ((0..16384).find(used).unwrap_or(16383), (0..16384).rfind(used).unwrap_or(0));
                    (lo..=hi).fold(lo, |best, i| if freq[i] > freq[best] { i } else { best }) as i32 - 8192
                };
                let (mx, my) = (mode(|v| v.x), mode(|v| v.y));
                let near = |v: &&Mv| (v.x - mx).abs() < 6 && (v.y - my).abs() < 6;
                let near: Vec<&Mv> = vectors.iter().filter(near).collect();
                let mean = |get: fn(&Mv) -> i32, mode: i32| {
                    let sum: i32 = near.iter().map(|v| get(v)).sum();
                    if near.is_empty() { 2 * mode } else { 2 * sum / near.len() as i32 }
                };
                for pel in [1, 2, 4] {
                    let want = (mean(|v| v.x, mx) * pel, mean(|v| v.y, my) * pel);
                    let global = global_motion(&vectors, pel as usize);
                    assert_eq!((global.x, global.y), want, "{n} vecteurs dans ±{range}, pel {pel}");
                }
            }
        }
    }
}
