//! Les petits filtres de la référence, un plan à la fois.
//!
//! QTGMC est un script. Il enchaîne des dizaines de filtres élémentaires, ceux de VapourSynth R76,
//! de RemoveGrainVS et de havsfunc r33 : mélanger deux images, prendre le minimum de trois lignes,
//! séparer les trames. Les voici, refaits à l'octet près ; chacun cite l'appel qu'il remplace.
//! `havs` les applique aux vidéos, `fused` en réunit plusieurs en un seul passage, et
//! tools/compare_havsfunc.py compare le tout à la référence.
//!
//! - `round` : d'un nombre à virgule à un octet, avec les arrondis de la référence ;
//! - `blend` : deux images en une, pixel par pixel ;
//! - `around` : un pixel et ses huit voisins ;
//! - `rgvs` : RemoveGrain, qui borne un pixel par ses voisins ;
//! - `fields` : les trames et les lignes ;
//! - `kobsf` : la réparation de QTGMC, une suite de ces filtres faite en un seul passage.

pub(crate) mod around;
pub(crate) mod blend;
mod fields;
mod kobsf;
mod rgvs;
mod round;

pub use around::{conv121, conv121_h, conv121_v};
pub use blend::{make_diff, mask_merge, merge, merge_diff, merge_px, merge_weight};
pub use fields::{crop_rows, field, pad_rows, pad_rows_by_field, weave};
pub use kobsf::{kobsf, kobsf_restore};
pub use rgvs::{remove_grain2, repair1, repair12, vertical_median};
pub(crate) use round::div_pow2_even;
pub use round::{expr_store, round_even};
