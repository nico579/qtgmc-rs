//! Les poids appris par tritical (GPL 2), dans le fichier que distribue znedi3.
//!
//! Le fichier n'a ni titre ni table : des nombres à la suite, qu'il faut savoir lire dans l'ordre.
//! Viennent les trieurs, l'ancien puis les trois nouveaux, et les prédicteurs, pour chaque nombre de
//! neurones et chaque fenêtre. Une seconde série de prédicteurs suit, apprise en comptant les erreurs
//! au carré (etype=1) ; havsfunc ne la demande jamais.

static FILE: &[u8] = include_bytes!("../../weights/nnedi3_weights.bin");

/// Une lecture du fichier, dans l'ordre.
pub struct Weights(std::slice::ChunksExact<'static, u8>);

impl Weights {
    /// À partir du nombre de rang `start`.
    pub fn at(start: usize) -> Weights {
        Weights(FILE[4 * start..].chunks_exact(4))
    }

    fn one(&mut self) -> f32 {
        let bytes = self.0.next().expect("fichier de poids trop court");
        f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    }

    pub fn array<const N: usize>(&mut self) -> [f32; N] {
        std::array::from_fn(|_| self.one())
    }

    pub fn vec(&mut self, n: usize) -> Vec<f32> {
        (0..n).map(|_| self.one()).collect()
    }
}

/// La moyenne, sommée en `f64` et dans l'ordre, comme znedi3 (std::accumulate).
pub fn mean(v: &[f32]) -> f64 {
    v.iter().fold(0.0, |sum, &x| sum + f64::from(x)) / v.len() as f64
}

/// Combien de nombres tient le fichier.
#[cfg(test)]
pub const COUNT: usize = FILE.len() / 4;
