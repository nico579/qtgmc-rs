//! QTGMC, le désentrelaceur, sans AviSynth ni VapourSynth.
//!
//! Le programme `qtgmc` n'est qu'une ligne de commande posée sur cette bibliothèque. On la lira de
//! haut en bas :
//!
//! - [`qtgmc`](mod@qtgmc) dit quoi faire, étape après étape : c'est par là qu'il faut commencer.
//! - Puis viennent les filtres que QTGMC appelle. [`mvtools`] suit le mouvement ; [`nnedi3`] et
//!   [`eedi3`] devinent les lignes qui manquent ; [`dfttest`] et [`fft3dfilter`] débruitent ;
//!   [`fmtc`] et [`zimg`] changent les dimensions ; [`text`] écrit sur l'image.
//! - Les petites fonctions de VapourSynth et de havsfunc sont dans [`havs`] pour tout un clip, et
//!   dans [`vs`] pour un plan. [`fused`] en fait plusieurs d'un coup, quand QTGMC les enchaîne.
//! - Dessous, l'ossature : [`pixel`], d'un octet ou de deux ; [`plane`], un plan ou une image ;
//!   [`clip`], une suite d'images, qu'on ne calcule que si on les demande ; [`y4m`], pour les lire et
//!   les écrire ; [`stream`], pour le faire sans en connaître la fin ; [`hosted`], pour travailler chez
//!   un autre programme, qui mène le film ; [`pool`], qui fait resservir la mémoire des images.
//! - Enfin les outils du calcul : `simd` et `fma`, qui s'adaptent au processeur, et [`fftw`], la
//!   transformée de Fourier.
//!
//! `docs/comprendre.md` explique ce que fait QTGMC sans rien supposer connu, et
//! `docs/pipeline-qtgmc.md` pourquoi le port est écrit ainsi.

#[cfg(all(windows, target_pointer_width = "32"))]
mod addresses;
pub mod clip;
pub mod dfttest;
pub mod eedi3;
pub mod fft3dfilter;
pub mod fftw;
mod fma;
pub mod fmtc;
pub mod font;
pub mod fused;
pub mod havs;
pub mod hosted;
pub mod mvtools;
pub mod nnedi3;
mod opencl;
pub mod pixel;
pub mod plane;
pub mod pool;
pub mod qtgmc;
pub mod simd;
pub mod stream;
#[cfg(test)]
mod test_film;
#[cfg(test)]
mod test_util;
pub mod text;
pub mod vs;
pub mod y4m;
pub mod zimg;

/// La version du programme, celle que disent aussi les greffons.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
