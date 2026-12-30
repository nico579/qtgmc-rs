//! La recherche du mouvement et ce qu'on en fait : vapoursynth-mvtools v24, porté pour
//! l'usage qu'en a QTGMC.
//!
//! On suit ici le chemin d'une image, chaque étape dans son fichier :
//!
//! - `planes` prépare les images où l'on cherche (MSuper) : `pyramid` les réduit, et
//!   `subpel` y ajoute les positions entre deux pixels, dont `wiener` calcule le filtre ;
//! - `analyse` trouve d'où vient chaque bloc (MAnalyse) : `search` est la recherche sur un
//!   niveau de la pyramide, et sa reprise sur d'autres blocs (MRecalculate), `sad` la mesure
//!   de la ressemblance, et `vectors` ce qu'on en rapporte, les champs de vecteurs ;
//! - `degrain` moyenne un bloc et ses pareils (MDegrain), `compensate` recompose une image
//!   voisine à la place de l'image courante (MCompensate) ; les blocs s'y recouvrent, ce que
//!   font `overlap`, et plus vite `strips` ;
//! - `mask` tire des vecteurs un masque (MMask), `flow_blur` un flou de bougé (MFlowBlur) ;
//!   `enlarge` y étend à tous les pixels ce que l'on sait des blocs.
//!
//! Le calcul est entier, comme l'original : les vecteurs et les images sont ceux de la
//! référence, à l'octet près. Beaucoup de fonctions gardent le nom, ou donnent celui, de leur
//! modèle en C++ (PlaneOfBlocks.cpp, GroupOfPlanes.c, MVFrame.cpp, MVDegrains.cpp,
//! MVCompensate.c, Overlap.cpp), pour qu'on puisse confronter les deux.

mod analyse;
mod compensate;
mod degrain;
mod enlarge;
mod flow_blur;
mod mask;
mod overlap;
mod planes;
mod pyramid;
mod sad;
mod search;
#[cfg(any(target_feature = "sse2", target_arch = "aarch64"))]
mod strips;
mod subpel;
mod vectors;
mod wiener;

pub use analyse::{AnalyseParams, Search, analyse, analyse_levels, manalyse};
pub use compensate::{compensate, mcompensate};
pub use degrain::{degrain, mdegrain};
pub use flow_blur::mflowblur;
pub use mask::{MaskKind, mmask};
pub use planes::{Level, Patch, PelPlane, SearchClip, Super, SuperClip, msuper, msuper_search};
pub use search::{RecalculateParams, mrecalculate};
pub use subpel::{Sharp, SubPixel};
pub use vectors::{Blocks, Mv, VectorClip, VectorField, serialize_vectors};
