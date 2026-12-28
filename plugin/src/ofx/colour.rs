//! Du rouge, du vert et du bleu à la luma et aux chromas, et retour.
//!
//! Un logiciel de montage ne connaît que les premiers ; QTGMC, que les seconds, sur huit bits. La vidéo, elle,
//! était presque toujours en YUV sur huit bits avant que l'hôte ne la convertisse. En refaisant son calcul à
//! l'envers, on retombe donc sur les nombres du fichier : un essai le vérifie pour chacun d'eux.
//!
//! Elle n'avait aussi qu'un point de chroma pour deux de luma, ou moins : l'hôte a inventé les autres, entre deux
//! points du fichier. On les laisse donc, et l'on ne garde que ceux des colonnes paires, où étaient les vrais.
//! QTGMC a un tiers de travail en moins, et ce sont ses propres points qu'on élargit à la fin.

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

/// Ce que pèsent le rouge et le bleu dans la clarté, et comment on la range sur huit bits.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Matrix {
    red: f32,
    blue: f32,
    /// Le noir, l'écart du noir au blanc, et celui des chromas.
    black: f32,
    luma: f32,
    chroma: f32,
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
    pub fn new(hd: bool, wide: bool) -> Matrix {
        let (red, blue) = if hd { (0.2126, 0.0722) } else { (0.299, 0.114) };
        let (black, luma, chroma) = if wide { (0.0, 255.0, 255.0) } else { (16.0, 219.0, 224.0) };
        Matrix { red, blue, black, luma, chroma }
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
    let Matrix { red, blue, black, luma: white, chroma } = *matrix;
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
    let Matrix { red, blue, black, luma: white, chroma } = *matrix;
    let green = 1.0 - red - blue;
    let (from_u, from_v) = (2.0 * (1.0 - blue) / chroma, 2.0 * (1.0 - red) / chroma);
    for (((rgb, &y), &u), &v) in to.as_chunks_mut::<N>().0.iter_mut().zip(y).zip(u).zip(v) {
        let luma = (f32::from(y) - black) / white;
        let (b, r) = (luma + from_u * (f32::from(u) - 128.0), luma + from_v * (f32::from(v) - 128.0));
        let g = (luma - red * r - blue * b) / green;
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

    /// Les nombres du fichier, passés par les couleurs de l'hôte, reviennent tels quels, tous.
    #[test]
    fn the_numbers_of_the_file_come_back() {
        for hd in [false, true] {
            let matrix = Matrix::new(hd, false);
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
                    assert_eq!(back, [<[u8; 256]>::try_from(y).unwrap(), us, vs], "hd {hd}, u {u}, v {v}");
                }
            }
        }
    }

    /// Le noir, le blanc et le gris sont où on les attend, et une couleur sur huit bits revient à un niveau près.
    #[test]
    fn eight_bit_colours_are_kept() {
        let matrix = Matrix::new(true, true);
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
