//! FFTW 3.3.10, pour les seules transformées dont QTGMC a besoin, au bit près.
//!
//! Une transformée de Fourier récrit une suite de nombres comme une somme d'ondes. Trois
//! morceaux de QTGMC en font une, et tous trois la demandent à FFTW, la bibliothèque de Matteo
//! Frigo et Steven G. Johnson :
//!
//! - MVTools, pour comparer deux blocs par leurs fréquences quand `DCT` le demande : [`Dct`] ;
//! - dfttest, un débruiteur : [`Dft16`] ;
//! - FFT3DFilter, un autre débruiteur : [`Dft32`].
//!
//! FFTW ne connaît pas une façon de faire une transformée, elle en connaît des milliers. Elle en
//! choisit une, qu'elle nomme un plan : comment couper la transformée en petites, de 3 à 32
//! valeurs, et par quels « codelets » calculer celles-ci. Sur le papier, tous les plans donnent
//! le même résultat. En machine, non : chaque somme est arrondie, et si l'ordre change, les
//! arrondis changent aussi. Pour rendre les octets de la référence, il faut donc suivre son plan,
//! et refaire les opérations de ses codelets une par une, dans l'ordre.
//!
//! `dct` et `dft` sont les plans, et `codelets` les petites transformées, qu'un outil a traduites.
//! `trig` calcule les rotations qui assemblent les petites en grandes, et `complex` contient les
//! opérations dont les codelets sont faits.

mod codelets;
mod complex;
mod dct;
mod dft;
mod trig;

pub use complex::Complex;
pub use dct::Dct;
pub use dft::{Dft16, Dft32};
