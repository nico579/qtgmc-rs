//! Les facteurs de rotation, calculés comme FFTW les calcule (kernel/trig.c).
//!
//! Pour assembler de petites transformées en une grande, on fait tourner des nombres complexes :
//! on les multiplie par exp(2iπm/n), autrement dit par un cosinus et un sinus. Un seul de ces
//! facteurs faux d'un bit, et le résultat change. On suit donc le chemin de FFTW, même là où il y
//! en aurait un plus court.

/// 2π, écrit comme dans FFTW.
#[allow(clippy::approx_constant, clippy::excessive_precision)]
const K2PI: f64 = 6.283_185_307_179_586_476_925_286_766_559;

/// Le cosinus et le sinus de 2πm/n (real_cexp). FFTW ramène l'angle au premier huitième du
/// tour, le seul où elle appelle cos et sin, puis revient par symétrie. libm, écrit en Rust,
/// rend les mêmes valeurs sur toute machine.
fn real_cexp(m: i64, n: i64) -> (f64, f64) {
    let quarter_n = n;
    let n = 4 * n;
    let mut m = 4 * m;
    let mut octant = 0;
    if m < 0 {
        m += n;
    }
    if m > n - m {
        m = n - m;
        octant |= 4;
    }
    if m - quarter_n > 0 {
        m -= quarter_n;
        octant |= 2;
    }
    if m > quarter_n - m {
        m = quarter_n - m;
        octant |= 1;
    }
    let theta = (K2PI * m as f64) / n as f64;
    let (mut c, mut s) = (libm::cos(theta), libm::sin(theta));
    if octant & 1 != 0 {
        std::mem::swap(&mut c, &mut s);
    }
    if octant & 2 != 0 {
        (c, s) = (-s, c);
    }
    if octant & 4 != 0 {
        s = -s;
    }
    (c, s)
}

/// La table des exp(2iπm/n), pour m de 0 à n - 1.
///
/// FFTW n'en garde pas les n valeurs. Elle en garde deux courtes listes, l'une des petits angles,
/// l'autre des grands pas, et multiplie l'une par l'autre (AWAKE_SQRTN_TABLE) : 123 se lit
/// « 1 centaine et 23 ». Le produit se fait en double, et s'arrondit en float à la fin.
pub(super) struct Trig {
    n: i64,
    shift: u32,
    /// exp(2iπm/n) pour m de 0 à 2^shift - 1.
    small: Vec<(f64, f64)>,
    /// La même pour les multiples de 2^shift.
    large: Vec<(f64, f64)>,
}

impl Trig {
    pub(super) fn new(n: i64) -> Trig {
        // choose_twshft : le nombre de chiffres de n en base 4.
        let mut shift = 0;
        let mut k = n;
        while k > 0 {
            shift += 1;
            k /= 4;
        }
        let radix = 1i64 << shift;
        let small = (0..radix).map(|i| real_cexp(i, n)).collect();
        let large = (0..(n + radix - 1) / radix).map(|i| real_cexp(i * radix, n)).collect();
        Trig { n, shift, small, large }
    }

    /// Le cosinus et le sinus de 2πm/n.
    pub(super) fn cexp(&self, m: i64) -> (f32, f32) {
        let m = if m < 0 { m + self.n } else { m };
        let (c0, s0) = self.small[(m & ((1 << self.shift) - 1)) as usize];
        let (c1, s1) = self.large[(m >> self.shift) as usize];
        ((c1 * c0 - s1 * s0) as f32, (s1 * c0 + c1 * s0) as f32)
    }
}
