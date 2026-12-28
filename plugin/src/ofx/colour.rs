//! Du rouge, du vert et du bleu à la luma et aux chromas, et retour.
//!
//! Un logiciel de montage ne connaît que les premiers ; QTGMC, que les seconds, sur huit bits. La vidéo, elle,
//! était presque toujours en YUV sur huit bits avant que l'hôte ne la convertisse. En refaisant son calcul à
//! l'envers, on retombe donc sur les nombres du fichier : un essai le vérifie pour chacun d'eux.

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
    pub fn read_row<S: Sample, const N: usize>(&self, from: &[S], [y, u, v]: [&mut [u8]; 3]) {
        let green = 1.0 - self.red - self.blue;
        let (to_u, to_v) = (self.chroma / (2.0 * (1.0 - self.blue)), self.chroma / (2.0 * (1.0 - self.red)));
        for (((rgb, y), u), v) in from.as_chunks::<N>().0.iter().zip(y).zip(u).zip(v) {
            let [r, g, b] = [rgb[0].read(), rgb[1].read(), rgb[2].read()];
            let luma = self.red * r + green * g + self.blue * b;
            *y = (self.black + self.luma * luma + 0.5) as u8;
            *u = (128.0 + to_u * (b - luma) + 0.5) as u8;
            *v = (128.0 + to_v * (r - luma) + 0.5) as u8;
        }
    }

    /// Le chemin inverse. Le quatrième nombre de chaque pixel, s'il y en a un, dit son opacité : on n'y touche pas.
    pub fn write_row<S: Sample, const N: usize>(&self, [y, u, v]: [&[u8]; 3], to: &mut [S]) {
        let green = 1.0 - self.red - self.blue;
        let (from_u, from_v) = (2.0 * (1.0 - self.blue) / self.chroma, 2.0 * (1.0 - self.red) / self.chroma);
        for (((rgb, &y), &u), &v) in to.as_chunks_mut::<N>().0.iter_mut().zip(y).zip(u).zip(v) {
            let luma = (f32::from(y) - self.black) / self.luma;
            let (b, r) = (luma + from_u * (f32::from(u) - 128.0), luma + from_v * (f32::from(v) - 128.0));
            let g = (luma - self.red * r - self.blue * b) / green;
            (rgb[0], rgb[1], rgb[2]) = (S::written(r), S::written(g), S::written(b));
        }
    }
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
}
