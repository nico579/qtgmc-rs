//! Les transformées des deux débruiteurs, dfttest et FFT3DFilter.
//!
//! Un bloc de pixels, parfois pris dans plusieurs images, devient un bloc de nombres complexes, un
//! par fréquence. Le débruiteur les retouche, et la transformée inverse rend des pixels.
//!
//! On transforme chaque ligne, puis chaque colonne, puis, s'il y a plusieurs images, la suite des
//! valeurs d'un même point de l'une à l'autre. L'inverse fait le chemin à rebours. Une ligne de n
//! pixels ne donne que n/2 + 1 nombres complexes : les autres répéteraient ceux-là. Rien n'est
//! normalisé, comme dans FFTW : l'aller et retour multiplie les pixels par leur nombre.
//!
//! Pour ces transformées, FFTW choisit son plan en chronométrant la machine. D'un démarrage à
//! l'autre, la référence pouvait donc rendre d'autres octets. Une « sagesse », fichier où FFTW
//! retient un choix déjà fait (tools/fftwf-wisdom.txt), le fixe désormais. Voici celui de dfttest
//! pour trois images, tel que FFTW l'écrit (fftwf_sprint_plan) ; les autres s'en déduisent, en
//! ôtant le temps ou en changeant de longueur :
//!
//! ```text
//! (rdft2-rank>=2/1
//!   (rdft2-rank>=2/1
//!     (rdft2-r2hc-direct-16-x48 "r2cf_16")                               les lignes
//!     (dft-vrank>=1-x3/1 (dft-direct-16-x9 "n1fv_16_avx2_128")))         les colonnes
//!   (dft-direct-3-x144 "n1fv_3_avx2_128"))                               le temps
//! ```

use super::codelets::*;
use super::complex::Complex;
#[cfg(target_feature = "sse2")]
use crate::fma::HwFma;
use crate::fma::{BaseFma, Fma};

/// Les transformées de dfttest : des blocs de 16 × 16 pixels, sur 1, 3 ou 5 images
/// (fftwf_plan_dft_r2c_2d et _3d, fftwf_plan_dft_c2r_2d et _3d).
pub struct Dft16 {
    images: usize,
}

impl Dft16 {
    /// Les nombres complexes d'une ligne.
    const PITCH: usize = 9;
    /// Ceux d'une image.
    const IMAGE: usize = 16 * Self::PITCH;

    /// Rien si `images` n'est pas 1, 3 ou 5.
    pub fn new(images: usize) -> Option<Dft16> {
        matches!(images, 1 | 3 | 5).then_some(Dft16 { images })
    }

    /// Les nombres complexes d'un bloc.
    pub fn complex_len(&self) -> usize {
        self.images * Self::IMAGE
    }

    /// Des pixels aux fréquences. `input` et `out` sont rangés image après image, ligne après
    /// ligne. F est la façon de n'arrondir qu'une fois ; `HwFma` veut un appelant compilé avec FMA.
    #[inline(always)]
    pub(crate) fn r2c<F: Fma>(&self, input: &[f32], out: &mut [Complex]) {
        let (input, out) = (&input[..self.images * 256], &mut out[..self.complex_len()]);
        rows_forward::<16>(input, out, Self::PITCH, r2cf_16);
        for image in out.chunks_exact_mut(Self::IMAGE) {
            columns(image, Self::PITCH, Self::PITCH, n1fv_16_avx2::<F>);
        }
        // Un bloc de plusieurs images est un tableau dont chaque ligne serait une image : le temps
        // en est la colonne.
        match self.images {
            3 => columns(out, Self::IMAGE, Self::IMAGE, n1fv_3_avx2::<F>),
            5 => columns(out, Self::IMAGE, Self::IMAGE, n1fv_5_avx),
            _ => {}
        }
    }

    /// Des fréquences aux pixels, de même. `input` sert de brouillon, et n'est plus bon à rien
    /// ensuite.
    #[inline(always)]
    pub(crate) fn c2r<F: Fma>(&self, input: &mut [Complex], out: &mut [f32]) {
        let (input, out) = (&mut input[..self.complex_len()], &mut out[..self.images * 256]);
        match self.images {
            3 => columns(input, Self::IMAGE, Self::IMAGE, n1bv_3_avx2::<F>),
            5 => columns(input, Self::IMAGE, Self::IMAGE, n1bv_5_avx2::<F>),
            _ => {}
        }
        for image in input.chunks_exact_mut(Self::IMAGE) {
            columns(image, Self::PITCH, Self::PITCH, n1bv_16_avx2::<F>);
        }
        rows_backward::<16>(input, out, Self::PITCH, r2cb_16);
    }
}

/// Les transformées de FFT3DFilter : un bloc de 32 × 32 pixels à la fois (fftwf_plan_many_dft_r2c
/// et _c2r, qui en font beaucoup d'affilée, chacun comme s'il était seul).
pub struct Dft32;

impl Dft32 {
    /// Les nombres complexes d'une ligne.
    const PITCH: usize = 17;
    /// Les nombres complexes d'un bloc.
    pub const COMPLEX_LEN: usize = 32 * Self::PITCH;

    /// Des pixels aux fréquences.
    pub fn r2c(input: &[f32], out: &mut [Complex]) {
        #[cfg(target_feature = "sse2")]
        if std::is_x86_feature_detected!("fma") {
            // SAFETY : FMA est présent, on vient de le vérifier.
            return unsafe { Self::r2c_fma(input, out) };
        }
        Self::r2c_with::<BaseFma>(input, out)
    }

    /// Des fréquences aux pixels ; `input` sert de brouillon.
    pub fn c2r(input: &mut [Complex], out: &mut [f32]) {
        #[cfg(target_feature = "sse2")]
        if std::is_x86_feature_detected!("fma") {
            // SAFETY : FMA est présent, on vient de le vérifier.
            return unsafe { Self::c2r_fma(input, out) };
        }
        Self::c2r_with::<BaseFma>(input, out)
    }

    #[cfg(target_feature = "sse2")]
    #[target_feature(enable = "fma")]
    fn r2c_fma(input: &[f32], out: &mut [Complex]) {
        Self::r2c_with::<HwFma>(input, out)
    }

    #[cfg(target_feature = "sse2")]
    #[target_feature(enable = "fma")]
    fn c2r_fma(input: &mut [Complex], out: &mut [f32]) {
        Self::c2r_with::<HwFma>(input, out)
    }

    #[inline(always)]
    fn r2c_with<F: Fma>(input: &[f32], out: &mut [Complex]) {
        let (input, out) = (&input[..1024], &mut out[..Self::COMPLEX_LEN]);
        rows_forward::<32>(input, out, Self::PITCH, r2cf_32);
        columns(out, Self::PITCH, Self::PITCH, n1fv_32_avx2::<F>);
    }

    #[inline(always)]
    fn c2r_with<F: Fma>(input: &mut [Complex], out: &mut [f32]) {
        let (input, out) = (&mut input[..Self::COMPLEX_LEN], &mut out[..1024]);
        columns(input, Self::PITCH, Self::PITCH, n1bv_32_avx2::<F>);
        rows_backward::<32>(input, out, Self::PITCH, r2cb_32);
    }
}

/// La transformée de chaque ligne : N pixels de `input` deviennent N/2 + 1 nombres complexes, au
/// début d'une ligne de `out` qui en compte `pitch`.
///
/// Le codelet rend N nombres réels, les parties réelles d'abord, puis les parties imaginaires à
/// rebours. Il en manque deux, celles du premier terme et du dernier, qui sont nulles.
#[inline(always)]
fn rows_forward<const N: usize>(
    input: &[f32],
    out: &mut [Complex],
    pitch: usize,
    codelet: impl Fn(&[f32], &mut [f32]),
) {
    let mut y = [0f32; N];
    for (row, o) in input.chunks_exact(N).zip(out.chunks_exact_mut(pitch)) {
        codelet(row, &mut y);
        o[0] = Complex { re: y[0], im: 0.0 };
        for k in 1..N / 2 {
            o[k] = Complex { re: y[k], im: y[N - k] };
        }
        o[N / 2] = Complex { re: y[N / 2], im: 0.0 };
    }
}

/// L'inverse de `rows_forward`.
#[inline(always)]
fn rows_backward<const N: usize>(
    input: &[Complex],
    out: &mut [f32],
    pitch: usize,
    codelet: impl Fn(&[f32], &mut [f32]),
) {
    let mut y = [0f32; N];
    for (row, o) in input.chunks_exact(pitch).zip(out.chunks_exact_mut(N)) {
        for k in 0..N / 2 + 1 {
            y[k] = row[k].re;
        }
        for k in 1..N / 2 {
            y[N - k] = row[k].im;
        }
        codelet(&y, o);
    }
}

/// La transformée, sur place, de chacune des `count` premières colonnes d'un tableau de N lignes
/// de `pitch` nombres complexes.
#[inline(always)]
fn columns<const N: usize>(
    block: &mut [Complex],
    pitch: usize,
    count: usize,
    codelet: impl Fn(&[Complex; N], &mut [Complex; N]),
) {
    let (mut a, mut b) = ([Complex::default(); N], [Complex::default(); N]);
    for x in 0..count {
        for (y, v) in a.iter_mut().enumerate() {
            *v = block[y * pitch + x];
        }
        codelet(&a, &mut b);
        for (y, v) in b.iter().enumerate() {
            block[y * pitch + x] = *v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fma::SoftFma;
    use crate::test_util::{Fnv, Lcg};

    /// Un nombre entre -256 et 256, comme dans tools/dfttest_pins.py et fft3dfilter_pins.py.
    fn draw(draws: &mut Lcg) -> f32 {
        ((draws.next() >> 40) as i64 - (1 << 23)) as f32 / 32768.0
    }

    fn draw_complex(draws: &mut Lcg) -> Complex {
        let re = draw(draws);
        Complex { re, im: draw(draws) }
    }

    fn add(print: &mut Fnv, values: &[Complex]) {
        for c in values {
            print.add(&c.re.to_le_bytes());
            print.add(&c.im.to_le_bytes());
        }
    }

    /// Les empreintes de 64 blocs passés aux fréquences, et de 64 autres qui en reviennent.
    #[inline(always)]
    fn dft16_prints<F: Fma>(images: usize) -> (u64, u64) {
        let dft = Dft16::new(images).unwrap();
        let mut real = vec![0f32; images * 256];
        let mut complex = vec![Complex::default(); dft.complex_len()];

        let (mut draws, mut there) = (Lcg(1000 * images as u64), Fnv::new());
        for _ in 0..64 {
            real.iter_mut().for_each(|v| *v = draw(&mut draws));
            dft.r2c::<F>(&real, &mut complex);
            add(&mut there, &complex);
        }
        let (mut draws, mut back) = (Lcg(1000 * images as u64 + 1), Fnv::new());
        for _ in 0..64 {
            complex.iter_mut().for_each(|c| *c = draw_complex(&mut draws));
            dft.c2r::<F>(&mut complex, &mut real);
            real.iter().for_each(|v| back.add(&v.to_le_bytes()));
        }
        (there.get(), back.get())
    }

    #[cfg(target_feature = "sse2")]
    #[target_feature(enable = "fma")]
    fn dft16_prints_hw(images: usize) -> (u64, u64) {
        dft16_prints::<HwFma>(images)
    }

    /// Les transformées de dfttest rendent, bit pour bit, ce que rend la DLL de FFTW de la
    /// référence, avec l'instruction FMA comme sans elle : empreintes de tools/dfttest_pins.py.
    #[test]
    fn dft16_matches_fftw() {
        let pins = [
            (1, (0x0307_6d7d_babc_0890, 0xf033_0be1_08ed_d80b)),
            (3, (0x7aaa_271a_2db0_53a5, 0x5275_6ed9_d852_7553)),
            (5, (0xdbc4_3bd1_ff5f_05a0, 0xf3d6_9c58_4391_92dd)),
        ];
        for (images, want) in pins {
            assert_eq!(dft16_prints::<SoftFma>(images), want, "{images} images, par le calcul");
            #[cfg(target_feature = "sse2")]
            if std::is_x86_feature_detected!("fma") {
                // SAFETY : FMA est présent, on vient de le vérifier.
                assert_eq!(unsafe { dft16_prints_hw(images) }, want, "{images} images, par l'instruction");
            }
        }
    }

    /// Celles de FFT3DFilter, contre le plan de la référence qui fait 504 blocs d'affilée :
    /// empreintes de tools/fft3dfilter_pins.py. Dans la référence, chaque ligne laisse la place d'un
    /// dix-huitième nombre complexe, que personne ne lit.
    #[test]
    fn dft32_matches_fftw() {
        for soft in [false, true] {
            let mut real = vec![0f32; 1024];
            let mut complex = vec![Complex::default(); Dft32::COMPLEX_LEN];

            let (mut draws, mut print) = (Lcg(3200), Fnv::new());
            for _ in 0..504 {
                real.iter_mut().for_each(|v| *v = draw(&mut draws));
                if soft {
                    Dft32::r2c_with::<SoftFma>(&real, &mut complex);
                } else {
                    Dft32::r2c(&real, &mut complex);
                }
                add(&mut print, &complex);
            }
            assert_eq!(print.get(), 0x16af_1c25_42fb_f71a, "aller, par le calcul : {soft}");

            let (mut draws, mut print) = (Lcg(3201), Fnv::new());
            for _ in 0..504 {
                for row in complex.chunks_exact_mut(17) {
                    row.iter_mut().for_each(|c| *c = draw_complex(&mut draws));
                    draw_complex(&mut draws);
                }
                if soft {
                    Dft32::c2r_with::<SoftFma>(&mut complex, &mut real);
                } else {
                    Dft32::c2r(&mut complex, &mut real);
                }
                real.iter().for_each(|v| print.add(&v.to_le_bytes()));
            }
            assert_eq!(print.get(), 0xaca2_2a22_4609_3936, "retour, par le calcul : {soft}");
        }
    }
}
