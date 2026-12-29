//! Le DCT de MVTools (DCTFFTW.cpp), pour les réglages `DCT` de 1 à 4.
//!
//! MVTools compare alors deux blocs par leurs fréquences plutôt que par leurs pixels. Il
//! transforme chaque bloc par une transformée en cosinus (DCT), ramène chaque coefficient à la
//! taille d'un pixel, et compte les écarts comme d'ordinaire. La transformée est de FFTW, à qui il
//! ne laisse pas le temps de chronométrer :
//!
//! ```text
//! fftwf_plan_r2r_2d(n, n, REDFT10, REDFT10, FFTW_ESTIMATE)
//! ```
//!
//! Le plan est donc toujours le même, et l'on a pu le lire dans la bibliothèque de la référence
//! (fftwf_sprint_plan). Les lignes passent d'abord, les colonnes ensuite, et selon leur longueur :
//!
//! - 8 valeurs ont leur codelet, `e10_8` ;
//! - 4, 16 et 32 passent par une transformée de Fourier de même longueur, le codelet `r2cf_n`,
//!   selon l'algorithme de John Makhoul (1980) ;
//! - 64 et 128 aussi, mais cette transformée-là est trop longue pour un codelet : on la coupe en
//!   transformées de 8 valeurs (`Split`).
//!
//! Chaque produit et chaque somme y est arrondi en `f32`, l'un après l'autre. Rust n'en fusionne
//! jamais sans qu'on le lui demande : le résultat est donc celui de FFTW, sur toute machine.

use super::codelets::{e10_8, hf2_8, hf2_16, r2cf_4, r2cf_8, r2cf_16, r2cf_32, r2cfII_8, r2cfII_16};
use super::trig::Trig;
use crate::pixel::{Depth, Pixel};

/// √2/2, tel que l'écrit DCTFFTW.cpp : un littéral float, lu sans passer par un double.
#[allow(clippy::approx_constant, clippy::excessive_precision)]
const SQRT_2_DIV_2: f32 = 0.707_106_781_186_547_524_400_844_362_104_85_f32;

/// Comment couper une transformée réelle trop longue (l'algorithme de Cooley et Tukey, 1965) : en
/// r transformées de m valeurs, dont on assemble les réponses, un terme de chacune à la fois.
/// Trois codelets font l'assemblage, selon le rang du terme.
struct Split {
    r: usize,
    m: usize,
    /// Pour le rang 0.
    first: fn(&[f32], &mut [f32]),
    /// Pour le rang m/2.
    middle: fn(&[f32], &mut [f32]),
    /// Pour les autres, qui vont par deux : j et m - j. Celui-ci fait d'abord tourner les termes.
    pair: fn(&mut [f32], &mut [f32], &[f32]),
    /// Les rotations qu'il faut lui donner, en multiples de la première ; il en tire les autres.
    rotations: &'static [i64],
}

const SPLIT_64: Split =
    Split { r: 8, m: 8, first: r2cf_8, middle: r2cfII_8, pair: hf2_8, rotations: &[1, 3, 7] };
const SPLIT_128: Split =
    Split { r: 16, m: 8, first: r2cf_16, middle: r2cfII_16, pair: hf2_16, rotations: &[1, 3, 9, 15] };

/// Le DCT des blocs de n × n pixels.
pub struct Dct {
    n: usize,
    /// Les rotations de l'algorithme de Makhoul : cosinus et sinus de πj/2n, pour j de 0 à n/2.
    rotations: Vec<f32>,
    /// Pour 64 et 128, la coupure, et les rotations de ses assemblages, tour après tour.
    split: Option<(&'static Split, Vec<f32>)>,
    /// De combien de bits réduire un coefficient pour qu'il tienne dans un pixel.
    shift: u32,
    /// La profondeur des pixels.
    depth: Depth,
}

impl Dct {
    /// Le DCT des blocs de n × n, si le port le connaît : n vaut 4, 8, 16, 32, 64 ou 128.
    pub fn new(n: usize, depth: Depth) -> Option<Dct> {
        if !matches!(n, 4 | 8 | 16 | 32 | 64 | 128) {
            return None;
        }
        let turn = Trig::new(4 * n as i64);
        let rotations = (0..=n / 2).flat_map(|j| <[f32; 2]>::from(turn.cexp(j as i64))).collect();
        let split = match n {
            64 => Some(&SPLIT_64),
            128 => Some(&SPLIT_128),
            _ => None,
        };
        let split = split.map(|split| {
            let turn = Trig::new((split.r * split.m) as i64);
            let rounds = 1..=(split.m as i64 - 1) / 2;
            let angles = rounds.flat_map(|j| split.rotations.iter().map(move |&e| j * e));
            (split, angles.flat_map(|a| <[f32; 2]>::from(turn.cexp(a))).collect())
        });
        // dctInit : le plus petit décalage tel que 1 << shift >= n².
        let shift = (n * n).next_power_of_two().trailing_zeros();
        Some(Dct { n, rotations, split, shift, depth })
    }

    /// dctBytes2D : le DCT du bloc qui commence en `src[off]`, un coefficient par pixel.
    ///
    /// Le premier coefficient, la moyenne du bloc, dépasse de loin les autres. Il prend la
    /// moitié de sa valeur, et deux bits de décalage de plus.
    pub fn pixels2d<P: Pixel>(&self, src: &[P], off: usize, pitch: usize, out: &mut [P]) {
        match self.n {
            4 => self.pixels2d_n::<_, 4>(src, off, pitch, out),
            8 => self.pixels2d_n::<_, 8>(src, off, pitch, out),
            16 => self.pixels2d_n::<_, 16>(src, off, pitch, out),
            32 => self.pixels2d_n::<_, 32>(src, off, pitch, out),
            64 => self.pixels2d_n::<_, 64>(src, off, pitch, out),
            _ => self.pixels2d_n::<_, 128>(src, off, pitch, out),
        }
    }

    fn pixels2d_n<P: Pixel, const N: usize>(&self, src: &[P], off: usize, pitch: usize, out: &mut [P]) {
        let pixels: [[f32; N]; N] = std::array::from_fn(|j| {
            let row = &src[off + j * pitch..off + j * pitch + N];
            std::array::from_fn(|i| row[i].real())
        });
        let mut coefficients = [[0f32; N]; N];
        self.forward(&pixels, &mut coefficients);
        let out = &mut out[..N * N];
        for (j, row) in coefficients.iter().enumerate() {
            float_to_pixels(row, self.shift, &mut out[j * N..j * N + N], self.depth);
        }
        let mean = round_even(coefficients[0][0] * 0.5) >> (self.shift + 2);
        out[0] = P::bounded(mean + P::depth(self.depth).neutral(), self.depth);
    }

    /// Le DCT d'un bloc, les lignes d'abord, sans normalisation, comme FFTW.
    fn forward<const N: usize>(&self, a: &[[f32; N]; N], b: &mut [[f32; N]; N]) {
        for j in 0..N {
            self.dct_1d(&a[j], &mut b[j]);
        }
        let mut col = [0f32; N];
        let mut res = [0f32; N];
        for i in 0..N {
            for j in 0..N {
                col[j] = b[j][i];
            }
            self.dct_1d(&col, &mut res);
            for j in 0..N {
                b[j][i] = res[j];
            }
        }
    }

    /// Le DCT de N valeurs (REDFT10 pour FFTW).
    #[inline]
    fn dct_1d<const N: usize>(&self, x: &[f32; N], y: &mut [f32; N]) {
        match N {
            8 => e10_8(x, y),
            4 => self.makhoul(x, y, r2cf_4),
            16 => self.makhoul(x, y, r2cf_16),
            32 => self.makhoul(x, y, r2cf_32),
            _ => self.makhoul(x, y, |a, b| self.fourier_in_two(a, b)),
        }
    }

    /// L'algorithme de Makhoul (apply_re10, reodft/reodft010e-r2hc.c) : ranger les valeurs
    /// d'indice pair, puis les impaires à rebours, prendre la transformée de Fourier de la suite,
    /// et faire tourner chaque terme.
    #[inline]
    fn makhoul<const N: usize>(&self, x: &[f32; N], y: &mut [f32; N], fourier: impl Fn(&[f32], &mut [f32])) {
        let w = &self.rotations[..N + 2];
        let mut buf = [0f32; N];
        buf[0] = x[0];
        let mut i = 1;
        while i < N - i {
            let k = i + i;
            buf[N - i] = x[k - 1];
            buf[i] = x[k];
            i += 1;
        }
        if i == N - i {
            buf[i] = x[N - 1];
        }
        // hc[i] est la partie réelle du terme i, hc[N - i] sa partie imaginaire.
        let mut hc = [0f32; N];
        fourier(&buf, &mut hc);
        y[0] = 2.0 * hc[0];
        let mut i = 1;
        while i < N - i {
            let a = 2.0 * hc[i];
            let b = 2.0 * hc[N - i];
            let (wa, wb) = (w[2 * i], w[2 * i + 1]);
            y[i] = wa * a + wb * b;
            y[N - i] = wb * a - wa * b;
            i += 1;
        }
        if i == N - i {
            y[i] = 2.0 * hc[i] * w[2 * i];
        }
    }

    /// La transformée de Fourier de 64 ou 128 valeurs réelles, en deux temps (rdft/hc2hc.c et
    /// hc2hc-direct.c). FFTW fait tout sur place, dans des tampons. Recopier une valeur ne
    /// l'arrondit pas, et chaque temps ne lit que ce que le précédent a écrit : on peut le faire
    /// plus simplement, le résultat est le même.
    fn fourier_in_two(&self, x: &[f32], y: &mut [f32]) {
        let (split, rotations) = self.split.as_ref().expect("coupure prévue pour 64 et 128");
        let (r, m) = (split.r, split.m);
        let (mut a, mut b) = ([0f32; 16], [0f32; 16]);
        // Une valeur sur r, à partir de la première, puis de la deuxième... : r suites de m
        // valeurs, transformées et rangées l'une après l'autre.
        for k in 0..r {
            for t in 0..m {
                a[t] = x[k + t * r];
            }
            r2cf_8(&a, &mut y[k * m..k * m + m]);
        }
        // Les r termes de même rang, pris un dans chaque suite, s'assemblent.
        for k in 0..r {
            a[k] = y[k * m];
        }
        (split.first)(&a, &mut b);
        for k in 0..r {
            y[k * m] = b[k];
        }
        let per_round = 2 * split.rotations.len();
        for j in 1..m / 2 {
            for k in 0..r {
                a[k] = y[j + k * m];
                b[k] = y[m - j + k * m];
            }
            (split.pair)(&mut a, &mut b, &rotations[(j - 1) * per_round..j * per_round]);
            for k in 0..r {
                y[j + k * m] = a[k];
                y[m - j + k * m] = b[k];
            }
        }
        for k in 0..r {
            a[k] = y[m / 2 + k * m];
        }
        (split.middle)(&a, &mut b);
        for k in 0..r {
            y[m / 2 + k * m] = b[k];
        }
    }
}

/// L'arrondi de Float2Pixels : au plus proche, et vers le pair à égale distance.
#[inline]
fn round_even(f: f32) -> i32 {
    f.round_ties_even() as i32
}

/// Float2Pixels : des coefficients, qui peuvent être négatifs, en pixels centrés sur le milieu.
#[inline]
fn float_to_pixels<P: Pixel>(row: &[f32], shift: u32, out: &mut [P], depth: Depth) {
    #[cfg(target_arch = "x86_64")]
    if let Some(out) = P::bytes_mut(out) {
        return float_to_bytes(row, shift, out);
    }
    float_to_pixels_base(row, shift, out, depth);
}

#[inline]
fn float_to_pixels_base<P: Pixel>(row: &[f32], shift: u32, out: &mut [P], depth: Depth) {
    let middle = P::depth(depth).neutral();
    for (o, &f) in out.iter_mut().zip(row) {
        *o = P::bounded((round_even(f * SQRT_2_DIV_2) >> shift) + middle, depth);
    }
}

/// La même chose pour des octets, quatre coefficients à la fois (Float2Pixels_SSE2) : cvtps2dq
/// arrondit comme `round_even`, packs et packus bornent comme `bounded`.
#[cfg(target_arch = "x86_64")]
#[inline]
fn float_to_bytes(row: &[f32], shift: u32, out: &mut [u8]) {
    use std::arch::x86_64::*;
    assert!(row.len().is_multiple_of(4) && out.len() == row.len());
    // SAFETY : SSE2 fait partie du socle x86-64 ; chaque groupe de quatre valeurs lues et d'octets
    // écrits tient dans `row` et `out` (vérifié).
    unsafe {
        let k = _mm_set1_ps(SQRT_2_DIV_2);
        let half = _mm_set1_epi16(128);
        let sh = _mm_cvtsi32_si128(shift as i32);
        for x in (0..row.len()).step_by(4) {
            let f = _mm_mul_ps(_mm_loadu_ps(row.as_ptr().add(x)), k);
            let i = _mm_sra_epi32(_mm_cvtps_epi32(f), sh);
            let i = _mm_add_epi16(_mm_packs_epi32(i, i), half);
            let b = _mm_cvtsi128_si32(_mm_packus_epi16(i, i));
            out[x..x + 4].copy_from_slice(&b.to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{Fnv, Lcg};

    /// L'empreinte de 64 blocs de N × N tirés au sort, transformés.
    fn print<const N: usize>() -> u64 {
        let dct = Dct::new(N, Depth::EIGHT).unwrap();
        let mut draws = Lcg(N as u64);
        let mut print = Fnv::new();
        let (mut a, mut b) = ([[0f32; N]; N], [[0f32; N]; N]);
        for _ in 0..64 {
            for v in a.as_flattened_mut() {
                *v = f32::from((draws.next() >> 56) as u8);
            }
            dct.forward(&a, &mut b);
            for c in b.as_flattened() {
                print.add(&c.to_le_bytes());
            }
        }
        print.get()
    }

    /// Les coefficients sont, bit pour bit, ceux de la DLL de FFTW de la référence : les
    /// empreintes viennent de tools/fftw_pins.py. Une comparaison plus large, 90 000 blocs tirés
    /// au sort ou extrêmes, a donné le même accord.
    #[test]
    fn dct_matches_fftw() {
        assert_eq!(print::<4>(), 0x862e_786d_b29c_3e69);
        assert_eq!(print::<8>(), 0xc519_6e8f_e3ad_e223);
        assert_eq!(print::<16>(), 0x4963_11d3_a930_50c1);
        assert_eq!(print::<32>(), 0x9878_fabb_91f1_1d8f);
        assert_eq!(print::<64>(), 0x3af4_5358_2728_4c33);
        assert_eq!(print::<128>(), 0xcf6b_8ebb_7cff_3d2a);
    }

    /// Un bloc uniforme n'a que sa moyenne, 4·n²·v, qui devient v/2 au-dessus du milieu ; tout le reste
    /// est nul.
    #[test]
    fn pixels_of_a_flat_block() {
        pixels_of_a_flat_block_on::<u8>(8);
        pixels_of_a_flat_block_on::<u16>(10);
        pixels_of_a_flat_block_on::<u16>(16);
        assert!([2, 256].iter().all(|&n| Dct::new(n, Depth::EIGHT).is_none()));
    }

    fn pixels_of_a_flat_block_on<P: Pixel>(bits: u32) {
        let depth = Depth::new(bits).unwrap();
        for n in [4, 8, 16, 32, 64, 128] {
            let dct = Dct::new(n, depth).unwrap();
            let mut out = vec![P::default(); n * n];
            for v in [0, 1, 100, depth.peak()] {
                dct.pixels2d(&vec![P::new(v); n * n], 0, n, &mut out);
                assert_eq!(out[0].int(), depth.neutral() + v / 2, "{n}x{n}, {v}, {bits} bits");
                assert!(out[1..].iter().all(|c| c.int() == depth.neutral()), "{n}x{n}, {v}, {bits} bits");
            }
        }
    }

    /// La conversion par quatre rend les octets de la conversion un à un, sur des coefficients de
    /// la taille de ceux d'un bloc de n × n : au plus 4·n²·255 en valeur absolue.
    #[test]
    fn float_to_bytes_matches_the_base() {
        let mut draws = Lcg(7);
        for n in [4usize, 8, 16, 32, 64, 128] {
            let shift = (n * n).trailing_zeros();
            let bound = (4 * n * n * 255) as i64;
            for _ in 0..200 {
                // Des quarts d'unité, pour tomber parfois à égale distance de deux entiers.
                let row: Vec<f32> =
                    (0..n).map(|_| ((draws.next() >> 20) as i64 % (8 * bound) - 4 * bound) as f32 / 4.0).collect();
                let (mut a, mut b) = (vec![0u8; n], vec![0u8; n]);
                float_to_pixels(&row, shift, &mut a, Depth::EIGHT);
                float_to_pixels_base(&row, shift, &mut b, Depth::EIGHT);
                assert_eq!(a, b, "{n}x{n}");
            }
        }
    }
}
