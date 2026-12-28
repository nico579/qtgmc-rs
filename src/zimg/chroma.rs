//! Où se placent les échantillons de chroma.
//!
//! Une chroma deux fois moins large que la luma a un échantillon pour deux pixels. Il peut être au
//! milieu des deux, ou sur celui de gauche ; de même dans la hauteur. C'est une convention, propre à
//! chaque format, et il faut la connaître pour changer la taille d'une image : sans quoi ses couleurs
//! glisseraient un peu de côté.

/// La propriété _ChromaLocation de VapourSynth, sous les noms du paramètre `chromaloc` de resize.
/// Quand rien ne la dit, on prend le centre, celui des captures de référence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChromaLoc {
    Left,
    #[default]
    Center,
    TopLeft,
    Top,
    BottomLeft,
    Bottom,
}

impl ChromaLoc {
    pub fn parse(s: &str) -> Option<ChromaLoc> {
        Some(match s.to_ascii_lowercase().as_str() {
            "left" => ChromaLoc::Left,
            "center" => ChromaLoc::Center,
            "top_left" => ChromaLoc::TopLeft,
            "top" => ChromaLoc::Top,
            "bottom_left" => ChromaLoc::BottomLeft,
            "bottom" => ChromaLoc::Bottom,
            _ => return None,
        })
    }

    /// Celui que désigne `_ChromaLocation`, un nombre, dans VapourSynth et dans AviSynth+.
    pub fn from_property(value: i64) -> Option<ChromaLoc> {
        use ChromaLoc::*;
        [Left, Center, TopLeft, Top, BottomLeft, Bottom].get(usize::try_from(value).ok()?).copied()
    }

    /// L'emplacement que donne la colorimétrie d'un en-tête Y4M, quand elle en donne un : 420jpeg (ou
    /// 420) au centre, 420mpeg2 à gauche, 420paldv en haut à gauche. 422 et 444 n'en disent rien.
    pub fn from_y4m(colorspace: &str) -> Option<ChromaLoc> {
        match colorspace {
            "420" | "420jpeg" => Some(ChromaLoc::Center),
            "420mpeg2" => Some(ChromaLoc::Left),
            "420paldv" => Some(ChromaLoc::TopLeft),
            _ => None,
        }
    }

    /// De combien d'échantillons celui-ci s'écarte du centre, vers la droite et vers le bas. `w` et
    /// `h` sont les tailles de la chroma, comptées en tailles de la luma : 0,5 pour la moitié, et 1
    /// quand elles sont les mêmes, auquel cas il n'y a qu'un emplacement.
    pub fn offset(self, w: f64, h: f64) -> (f64, f64) {
        let edge = |ratio: f64| 0.5 - 0.5 * ratio;
        let x = match self {
            ChromaLoc::Left | ChromaLoc::TopLeft | ChromaLoc::BottomLeft => -edge(w),
            _ => 0.0,
        };
        let y = match self {
            ChromaLoc::TopLeft | ChromaLoc::Top => -edge(h),
            ChromaLoc::BottomLeft | ChromaLoc::Bottom => edge(h),
            _ => 0.0,
        };
        (x, y)
    }
}
