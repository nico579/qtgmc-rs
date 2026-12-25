//! fmtconv, de Laurent de Soras, change la taille des images. QTGMC lui demande deux choses :
//!
//! - `bob` : compléter une trame, qui n'a qu'une ligne sur deux, en une image entière ;
//! - `gauss` : un flou en cloche, sous couvert de réduire l'image d'un millionième de pixel.
//!
//! On suit la version r30 à l'octet près, avec ses coefficients entiers, leurs corrections, et le
//! passage par 16 bits avant le retour à 8 (fmtc.bitdepth, dmode=1).

mod bob;
mod gauss;

pub use bob::bob_field;
pub use gauss::GaussBlur;
