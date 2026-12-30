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
use crate::simd::Lanes;

// Ces trois boucles sont des macros, et non des fonctions à qui l'on passerait le codelet. D'un codelet reçu en
// paramètre, le compilateur fait parfois une fonction à part, où il n'a plus les instructions de l'appelant :
// chaque opération sur un registre y devient un appel, et dfttest allait alors quatorze fois moins vite.

/// La transformée de chaque ligne : N pixels de `$input` deviennent N/2 + 1 nombres complexes, au
/// début d'une ligne de `$out` qui en compte `$pitch`.
///
/// Le codelet rend N nombres réels, les parties réelles d'abord, puis les parties imaginaires à
/// rebours. Il en manque deux, celles du premier terme et du dernier, qui sont nulles.
macro_rules! rows_forward {
    ($n:literal, $codelet:expr, $input:expr, $out:expr, $pitch:expr) => {{
        let zero = Lanes::all(0.0);
        let mut y = [zero; $n];
        for (row, o) in $input.chunks_exact($n).zip($out.chunks_exact_mut($pitch)) {
            $codelet(row, &mut y);
            o[0] = Complex { re: y[0], im: zero };
            for k in 1..$n / 2 {
                o[k] = Complex { re: y[k], im: y[$n - k] };
            }
            o[$n / 2] = Complex { re: y[$n / 2], im: zero };
        }
    }};
}

/// L'inverse de `rows_forward`.
macro_rules! rows_backward {
    ($n:literal, $codelet:expr, $input:expr, $out:expr, $pitch:expr) => {{
        let mut y = [Lanes::all(0.0); $n];
        for (row, o) in $input.chunks_exact($pitch).zip($out.chunks_exact_mut($n)) {
            for k in 0..$n / 2 + 1 {
                y[k] = row[k].re;
            }
            for k in 1..$n / 2 {
                y[$n - k] = row[k].im;
            }
            $codelet(&y, o);
        }
    }};
}

/// La transformée, sur place, de chacune des `$count` premières colonnes d'un tableau de N lignes
/// de `$pitch` nombres complexes.
macro_rules! columns {
    ($n:literal, $codelet:expr, $block:expr, $pitch:expr, $count:expr) => {{
        let (mut a, mut b) = ([Complex::default(); $n], [Complex::default(); $n]);
        for x in 0..$count {
            for y in 0..$n {
                a[y] = $block[y * $pitch + x];
            }
            $codelet(&a, &mut b);
            for y in 0..$n {
                $block[y * $pitch + x] = b[y];
            }
        }
    }};
}

/// Les transformées de dfttest : des blocs de 16 × 16 pixels, sur 1, 3 ou 5 images
/// (fftwf_plan_dft_r2c_2d et _3d, fftwf_plan_dft_c2r_2d et _3d).
///
/// L'espace et le temps s'y font à part. Dans les plans de FFTW aussi l'un suit l'autre, et ce que devient une
/// image ne dépend du reste du bloc que par le temps : qui n'en veut qu'une au retour ne refait qu'elle.
///
/// `V` mène plusieurs blocs de front ; F est la façon de n'arrondir qu'une fois. `HwFma` veut un appelant
/// compilé avec FMA.
pub struct Dft16 {
    images: usize,
}

impl Dft16 {
    /// Les nombres complexes d'une ligne.
    const PITCH: usize = 9;
    /// Ceux d'une image.
    pub const IMAGE: usize = 16 * Self::PITCH;

    /// Rien si `images` n'est pas 1, 3 ou 5.
    pub fn new(images: usize) -> Option<Dft16> {
        matches!(images, 1 | 3 | 5).then_some(Dft16 { images })
    }

    /// Les nombres complexes d'un bloc.
    pub fn complex_len(&self) -> usize {
        self.images * Self::IMAGE
    }

    /// Des pixels d'une image du bloc, rangés ligne après ligne, aux fréquences.
    #[inline(always)]
    pub(crate) fn r2c<F: Fma, V: Lanes>(input: &[V], out: &mut [Complex<V>]) {
        let (input, out) = (&input[..256], &mut out[..Self::IMAGE]);
        rows_forward!(16, r2cf_16::<V>, input, out, Self::PITCH);
        columns!(16, n1fv_16_avx2::<F, V>, out, Self::PITCH, Self::PITCH);
    }

    /// Puis, sur place, de ces images à leurs fréquences dans le temps.
    #[inline(always)]
    pub(crate) fn forward_in_time<F: Fma, V: Lanes>(&self, block: &mut [Complex<V>]) {
        // Un bloc de plusieurs images est un tableau dont chaque ligne serait une image : le temps
        // en est la colonne.
        let block = &mut block[..self.complex_len()];
        match self.images {
            3 => columns!(3, n1fv_3_avx2::<F, V>, block, Self::IMAGE, Self::IMAGE),
            5 => columns!(5, n1fv_5_avx::<V>, block, Self::IMAGE, Self::IMAGE),
            _ => {}
        }
    }

    /// L'inverse de `forward_in_time`.
    #[inline(always)]
    pub(crate) fn backward_in_time<F: Fma, V: Lanes>(&self, block: &mut [Complex<V>]) {
        let block = &mut block[..self.complex_len()];
        match self.images {
            3 => columns!(3, n1bv_3_avx2::<F, V>, block, Self::IMAGE, Self::IMAGE),
            5 => columns!(5, n1bv_5_avx2::<F, V>, block, Self::IMAGE, Self::IMAGE),
            _ => {}
        }
    }

    /// Des fréquences d'une image à ses pixels. `input` sert de brouillon, et n'est plus bon à rien
    /// ensuite.
    #[inline(always)]
    pub(crate) fn c2r<F: Fma, V: Lanes>(input: &mut [Complex<V>], out: &mut [V]) {
        let (input, out) = (&mut input[..Self::IMAGE], &mut out[..256]);
        columns!(16, n1bv_16_avx2::<F, V>, input, Self::PITCH, Self::PITCH);
        rows_backward!(16, r2cb_16::<V>, input, out, Self::PITCH);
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
        rows_forward!(32, r2cf_32::<f32>, input, out, Self::PITCH);
        columns!(32, n1fv_32_avx2::<F, f32>, out, Self::PITCH, Self::PITCH);
    }

    #[inline(always)]
    fn c2r_with<F: Fma>(input: &mut [Complex], out: &mut [f32]) {
        let (input, out) = (&mut input[..Self::COMPLEX_LEN], &mut out[..1024]);
        columns!(32, n1bv_32_avx2::<F, f32>, input, Self::PITCH, Self::PITCH);
        rows_backward!(32, r2cb_32::<f32>, input, out, Self::PITCH);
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
            for (image, out) in real.chunks_exact(256).zip(complex.chunks_exact_mut(Dft16::IMAGE)) {
                Dft16::r2c::<F, f32>(image, out);
            }
            dft.forward_in_time::<F, f32>(&mut complex);
            add(&mut there, &complex);
        }
        let (mut draws, mut back) = (Lcg(1000 * images as u64 + 1), Fnv::new());
        for _ in 0..64 {
            complex.iter_mut().for_each(|c| *c = draw_complex(&mut draws));
            dft.backward_in_time::<F, f32>(&mut complex);
            for (image, out) in complex.chunks_exact_mut(Dft16::IMAGE).zip(real.chunks_exact_mut(256)) {
                Dft16::c2r::<F, f32>(image, out);
            }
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
