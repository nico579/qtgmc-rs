//! Du rouge, du vert et du bleu à la luma et aux chromas, et retour.
//!
//! Un logiciel de montage ne connaît que les premiers ; QTGMC, que les seconds, sur huit bits. La vidéo, elle,
//! était presque toujours en YUV sur huit bits avant que l'hôte ne la convertisse. En refaisant son calcul à
//! l'envers, on retombe donc sur les nombres du fichier : un essai le vérifie pour chacun d'eux.
//!
//! Elle n'avait aussi qu'un point de chroma pour deux de luma, ou moins : l'hôte a inventé les autres, entre deux
//! points du fichier. On les laisse donc, et l'on ne garde que ceux des colonnes paires, où étaient les vrais.
//! QTGMC a un tiers de travail en moins, et ce sont ses propres points qu'on élargit à la fin.
//!
//! Enfin, une vidéo ne compte pas la lumière, mais ce qu'en voit l'œil, qui distingue bien mieux deux gris sombres que
//! deux gris clairs : la moitié de ses nombres servent au premier cinquième de la lumière. Un logiciel de trucage, lui,
//! préfère compter la lumière même, pour que deux lampes en vaillent deux. Rangés tels quels sur huit bits, ses gris
//! sombres n'auraient plus que quelques marches : on repasse donc par la courbe de la vidéo ([`Curve`]).

use std::sync::LazyLock;

/// Un pixel, tel que l'hôte le range.
pub trait Sample: Copy + Default {
    /// Le blanc vaut 1.
    fn read(self) -> f32;
    fn written(value: f32) -> Self;
}

impl Sample for u8 {
    fn read(self) -> f32 {
        f32::from(self) / 255.0
    }

    fn written(value: f32) -> u8 {
        (value * 255.0 + 0.5) as u8
    }
}

impl Sample for u16 {
    fn read(self) -> f32 {
        f32::from(self) / 65535.0
    }

    fn written(value: f32) -> u16 {
        (value * 65535.0 + 0.5) as u16
    }
}

impl Sample for f32 {
    fn read(self) -> f32 {
        self
    }

    fn written(value: f32) -> f32 {
        value
    }
}

/// Une fonction, connue en des points assez serrés pour qu'entre deux une droite suffise.
///
/// Un nombre à virgule s'écrit comme on fait en astronomie : un ordre de grandeur, puis des chiffres. Ses bits de tête
/// donnent donc d'eux-mêmes le rang du point qui le précède : [`STEPS`](Curve::STEPS) par doublement, de 2^-12 à 8.
/// Les couleurs les plus vives que sache écrire une vidéo n'y atteignent pas 5, le blanc valant 1.
struct Curve([f32; Curve::POINTS + 1]);

impl Curve {
    const FIRST: u32 = 0x3980_0000; // 2^-12
    const STEPS: usize = 64;
    const POINTS: usize = 15 * Curve::STEPS;
    /// Combien de bits restent après ceux du rang.
    const REST: u32 = 23 - Curve::STEPS.ilog2();

    fn new(f: impl Fn(f32) -> f32) -> Curve {
        Curve(std::array::from_fn(|i| f(f32::from_bits(Curve::FIRST + ((i as u32) << Curve::REST)))))
    }

    #[inline(always)]
    fn at(&self, x: f32) -> f32 {
        let bits = x.abs().to_bits();
        if bits < Curve::FIRST {
            // Si près du noir, les deux courbes sont des droites.
            return x * (self.0[0] / f32::from_bits(Curve::FIRST));
        }
        let i = ((bits - Curve::FIRST) >> Curve::REST).min(Curve::POINTS as u32 - 1) as usize;
        let rest = (bits & ((1 << Curve::REST) - 1)) as f32 / (1 << Curve::REST) as f32;
        (self.0[i] + rest * (self.0[i + 1] - self.0[i])).copysign(x)
    }
}

/// De la lumière aux nombres de la vidéo, d'après la norme de la télévision (Rec. 709, et Rec. 601 avant elle), puis
/// des nombres à la lumière. La norme donne ses constantes arrondies, 0,018 et 1,099 ; à celles-ci, les deux morceaux
/// de la courbe se raccordent sans marche.
static CURVES: LazyLock<[Curve; 2]> = LazyLock::new(|| {
    const KNEE: f32 = 0.018_053_97;
    const TOP: f32 = 1.099_296_8;
    let code = |light: f32| if light < KNEE { 4.5 * light } else { TOP * light.powf(0.45) - (TOP - 1.0) };
    let light = |code: f32| if code < 4.5 * KNEE { code / 4.5 } else { ((code + TOP - 1.0) / TOP).powf(1.0 / 0.45) };
    [Curve::new(code), Curve::new(light)]
});

/// Ce que pèsent le rouge et le bleu dans la clarté, et comment on la range sur huit bits.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Matrix {
    red: f32,
    blue: f32,
    /// Le noir, l'écart du noir au blanc, et celui des chromas.
    black: f32,
    luma: f32,
    chroma: f32,
    /// L'hôte compte la lumière, et non les nombres de la vidéo.
    linear: bool,
}

/// Compile une boucle deux fois : pour tout processeur, et pour ceux qui mènent huit nombres d'un coup (AVX2). Le
/// calcul est le même, et ses arrondis aussi. C'est le `multiversion!` de la bibliothèque, qu'elle garde pour elle.
macro_rules! twice {
    ($loop:ident::<$s:ident, $n:ident>($matrix:ident: &Matrix, $($a:ident: $t:ty),*)) => {{
        #[cfg(target_arch = "x86_64")]
        {
            #[target_feature(enable = "avx2")]
            fn avx2<$s: Sample, const $n: usize>($matrix: &Matrix, $($a: $t),*) {
                $loop::<$s, $n>($matrix, $($a),*)
            }
            if std::is_x86_feature_detected!("avx2") {
                // SAFETY : AVX2 est présent, on vient de le vérifier.
                return unsafe { avx2::<$s, $n>($matrix, $($a),*) };
            }
        }
        $loop::<$s, $n>($matrix, $($a),*)
    }};
}

impl Matrix {
    /// Celle de la télévision ordinaire (`hd` faux), ou de la haute définition.
    ///
    /// Avec `wide`, le noir vaut 0 et le blanc 255. C'est ce qu'il faut quand l'hôte range lui-même ses couleurs sur
    /// huit bits : les tasser de 16 à 235, comme fait la vidéo, en confondrait une sur sept. S'il les donne en
    /// nombres à virgule, on fait comme elle, et ce qu'elle a de plus blanc que le blanc n'est pas perdu.
    pub fn new(hd: bool, wide: bool, linear: bool) -> Matrix {
        let (red, blue) = if hd { (0.2126, 0.0722) } else { (0.299, 0.114) };
        let (black, luma, chroma) = if wide { (0.0, 255.0, 255.0) } else { (16.0, 219.0, 224.0) };
        Matrix { red, blue, black, luma, chroma, linear }
    }

    /// Une ligne de l'hôte, de `N` nombres par pixel, en trois lignes à nous.
    pub fn read_row<S: Sample, const N: usize>(&self, from: &[S], to: [&mut [u8]; 3]) {
        let matrix = self;
        twice!(read_row::<S, N>(matrix: &Matrix, from: &[S], to: [&mut [u8]; 3]))
    }

    /// Le chemin inverse. Le quatrième nombre de chaque pixel, s'il y en a un, dit son opacité : on n'y touche pas.
    pub fn write_row<S: Sample, const N: usize>(&self, from: [&[u8]; 3], to: &mut [S]) {
        let matrix = self;
        twice!(write_row::<S, N>(matrix: &Matrix, from: [&[u8]; 3], to: &mut [S]))
    }
}

#[inline(always)]
fn read_row<S: Sample, const N: usize>(matrix: &Matrix, from: &[S], [y, u, v]: [&mut [u8]; 3]) {
    let Matrix { red, blue, black, luma: white, chroma, linear } = *matrix;
    let curve = linear.then(|| &CURVES[0]);
    let green = 1.0 - red - blue;
    let (to_u, to_v) = (chroma / (2.0 * (1.0 - blue)), chroma / (2.0 * (1.0 - red)));
    // Par petits paquets : d'abord ranger ensemble les rouges, les verts et les bleus, puis calculer sur chaque
    // rangée. Le compilateur sait alors mener plusieurs pixels de front.
    const BLOCK: usize = 32;
    let mut done = [[0u8; BLOCK]; 3];
    for (block, pixels) in from.as_chunks::<N>().0.chunks(BLOCK).enumerate() {
        let [mut r, mut g, mut b] = [[0f32; BLOCK]; 3];
        for (i, rgb) in pixels.iter().enumerate() {
            (r[i], g[i], b[i]) = (rgb[0].read(), rgb[1].read(), rgb[2].read());
        }
        if let Some(curve) = curve {
            [&mut r, &mut g, &mut b].into_iter().flatten().for_each(|value| *value = curve.at(*value));
        }
        for i in 0..BLOCK {
            let luma = red * r[i] + green * g[i] + blue * b[i];
            done[0][i] = level(black + white * luma);
            done[1][i] = level(128.0 + to_u * (b[i] - luma));
            done[2][i] = level(128.0 + to_v * (r[i] - luma));
        }
        let at = block * BLOCK..block * BLOCK + pixels.len();
        y[at.clone()].copy_from_slice(&done[0][..pixels.len()]);
        u[at.clone()].copy_from_slice(&done[1][..pixels.len()]);
        v[at].copy_from_slice(&done[2][..pixels.len()]);
    }
}

/// Le niveau le plus proche, de 0 à 255.
#[inline(always)]
#[allow(clippy::manual_clamp)] // `clamp` laisserait passer ce qui n'est pas un nombre.
fn level(value: f32) -> u8 {
    let value = (value + 0.5).max(0.0).min(255.0);
    // SAFETY : entre 0 et 255, et `max` a écarté ce qui n'est pas un nombre. Laisser Rust le revérifier double le temps
    // de la lecture.
    unsafe { value.to_int_unchecked::<i32>() as u8 }
}

#[inline(always)]
fn write_row<S: Sample, const N: usize>(matrix: &Matrix, [y, u, v]: [&[u8]; 3], to: &mut [S]) {
    let Matrix { red, blue, black, luma: white, chroma, linear } = *matrix;
    let curve = linear.then(|| &CURVES[1]);
    let green = 1.0 - red - blue;
    let (from_u, from_v) = (2.0 * (1.0 - blue) / chroma, 2.0 * (1.0 - red) / chroma);
    for (((rgb, &y), &u), &v) in to.as_chunks_mut::<N>().0.iter_mut().zip(y).zip(u).zip(v) {
        let luma = (f32::from(y) - black) / white;
        let (b, r) = (luma + from_u * (f32::from(u) - 128.0), luma + from_v * (f32::from(v) - 128.0));
        let g = (luma - red * r - blue * b) / green;
        let [r, g, b] = [r, g, b].map(|value| curve.map_or(value, |curve| curve.at(value)));
        (rgb[0], rgb[1], rgb[2]) = (S::written(r), S::written(g), S::written(b));
    }
}

/// Une ligne de chroma, à la largeur de la luma : entre deux points, leur moyenne.
pub fn widen(half: &[u8], wide: &mut [u8]) {
    let (pairs, Some(&last)) = (wide.as_chunks_mut::<2>().0, half.last()) else { return };
    for (pair, &[a, b]) in pairs.iter_mut().zip(half.array_windows::<2>()) {
        *pair = [a, (u16::from(a) + u16::from(b)).div_ceil(2) as u8];
    }
    pairs[half.len() - 1] = [last; 2];
}

/// Une colonne de chroma sur deux, à partir de la première.
pub fn halve(wide: &[u8], half: &mut [u8]) {
    half.iter_mut().zip(wide.as_chunks::<2>().0).for_each(|(out, pair)| *out = pair[0]);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les nombres du fichier, passés par les couleurs de l'hôte, reviennent tels quels, tous. Même s'il les a changés
    /// en lumière.
    #[test]
    fn the_numbers_of_the_file_come_back() {
        for (hd, linear) in [(false, false), (true, false), (false, true), (true, true)] {
            let matrix = Matrix::new(hd, false, linear);
            for u in 0..=255 {
                // Une ligne par paire de chromas : toutes les lumas à la suite.
                for v in (0..=255).step_by(5) {
                    let y: Vec<u8> = (0..=255).collect();
                    let (us, vs) = ([u; 256], [v; 256]);
                    let mut rgba = [0f32; 1024];
                    matrix.write_row::<f32, 4>([&y, &us, &vs], &mut rgba);
                    let mut back = [[0u8; 256]; 3];
                    let [a, b, c] = &mut back;
                    matrix.read_row::<f32, 4>(&rgba, [a, b, c]);
                    let file = [<[u8; 256]>::try_from(y).unwrap(), us, vs];
                    assert_eq!(back, file, "hd {hd}, linear {linear}, u {u}, v {v}");
                }
            }
        }
    }

    /// Le noir, le blanc et le gris sont où on les attend, et une couleur sur huit bits revient à un niveau près.
    #[test]
    fn eight_bit_colours_are_kept() {
        let matrix = Matrix::new(true, true, false);
        for (grey, luma) in [(0u8, 0), (255, 255), (77, 77)] {
            let (mut y, mut u, mut v) = ([9], [9], [9]);
            matrix.read_row::<u8, 3>(&[grey; 3], [&mut y, &mut u, &mut v]);
            assert_eq!((y[0], u[0], v[0]), (luma, 128, 128));
        }
        for r in (0..=255).step_by(17) {
            for g in (0..=255).step_by(17) {
                for b in (0..=255u8).step_by(17) {
                    let (mut y, mut u, mut v) = ([0], [0], [0]);
                    matrix.read_row::<u8, 3>(&[r, g, b], [&mut y, &mut u, &mut v]);
                    let mut back = [0u8; 3];
                    matrix.write_row::<u8, 3>([&y, &u, &v], &mut back);
                    let off = back.iter().zip([r, g, b]).map(|(x, y)| x.abs_diff(y)).max().unwrap();
                    assert!(off <= 1, "{:?} revient en {back:?}", [r, g, b]);
                }
            }
        }
    }

    /// La courbe en points vaut la vraie, du noir jusqu'au-delà du blanc, et l'une défait ce que fait l'autre.
    #[test]
    fn the_curves_follow_the_standard() {
        let [code, light] = &*CURVES;
        for i in -2000..=20000 {
            let x = i as f32 / 10000.0;
            let exact = if x.abs() < 0.018 { 4.5 * x.abs() } else { 1.099 * x.abs().powf(0.45) - 0.099 };
            // À l'arrondi près des constantes de la norme : un seizième de niveau sur 255.
            assert!((code.at(x) - exact.copysign(x)).abs() < 2.5e-4, "{x} : {} pour {exact}", code.at(x));
            // Un quarantième de niveau : c'est ce que perd une droite entre deux points.
            assert!((light.at(code.at(x)) - x).abs() < 1e-4, "{x} revient en {}", light.at(code.at(x)));
        }
    }

    /// Élargie puis réduite, une ligne de chroma est la même.
    #[test]
    fn chroma_keeps_its_own_points() {
        let mut wide = [0; 8];
        widen(&[10, 20, 255, 0], &mut wide);
        assert_eq!(wide, [10, 15, 20, 138, 255, 128, 0, 0]);
        let mut half = [9; 4];
        halve(&wide, &mut half);
        assert_eq!(half, [10, 20, 255, 0]);
    }
}
