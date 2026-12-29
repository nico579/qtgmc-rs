//! Ce que les essais partagent : des nombres tirés au sort, toujours les mêmes, et une empreinte.

/// Un générateur congruentiel linéaire. Les outils qui relèvent les empreintes de la référence
/// (tools/fftw_pins.py, dfttest_pins.py, fft3dfilter_pins.py) ont le même : partis du même nombre,
/// le port et la référence reçoivent les mêmes données.
pub(crate) struct Lcg(pub u64);

impl Lcg {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0
    }

    /// Un octet quelconque. Les bits du haut sont les mieux mêlés de ce générateur.
    pub(crate) fn byte(&mut self) -> u8 {
        (self.next() >> 56) as u8
    }

    /// Un nombre quelconque de `n` bits ; de 8, c'est celui de `byte`.
    pub(crate) fn bits(&mut self, n: u32) -> i32 {
        (self.next() >> (64 - n)) as i32
    }

    /// Un nombre de 0 à `n` - 1.
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        ((self.next() >> 32) * n) >> 32
    }

    /// Un nombre à virgule, de -n à n.
    pub(crate) fn around(&mut self, n: f32) -> f32 {
        ((self.next() >> 32) as f32 / u32::MAX as f32 * 2.0 - 1.0) * n
    }
}

/// L'empreinte FNV-1a sur 64 bits d'une suite d'octets : un nombre qui change dès qu'un seul
/// d'entre eux change.
pub(crate) struct Fnv(u64);

impl Fnv {
    pub(crate) fn new() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325)
    }

    pub(crate) fn add(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    pub(crate) fn get(&self) -> u64 {
        self.0
    }
}
