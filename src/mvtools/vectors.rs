//! Des champs de vecteurs : ce que rend la recherche du mouvement, et que lisent les filtres.
//!
//! À chaque bloc de l'image répond un vecteur, qui mène au bloc le plus ressemblant d'une image
//! voisine, et une SAD, la somme des écarts qui restent entre les deux. C'est elle qui dit ce que
//! vaut le vecteur, car le plus ressemblant peut être encore fort différent. Quand trop de blocs
//! en sont là, la scène a changé, et le champ entier ne sert plus (`VectorField::usable`).

use crate::clip::Node;
use crate::pixel::Depth;
use crate::pool::filled;

/// Un vecteur et sa SAD, dans la disposition de C : `search::rows` lit x et y d'un seul coup.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mv {
    pub x: i32,
    pub y: i32,
    pub sad: i64,
}

/// Une image découpée en blocs carrés, qui d'ordinaire se recouvrent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blocks {
    /// Combien de blocs en largeur, et en hauteur.
    pub nbx: usize,
    pub nby: usize,
    /// Leur côté, et la distance de l'un à l'autre, plus courte quand ils se recouvrent.
    pub blk: usize,
    pub step: usize,
}

impl Blocks {
    pub fn new(w: usize, h: usize, blk: usize, overlap: usize) -> Blocks {
        let step = blk - overlap;
        let along = |length: usize| length.saturating_sub(overlap) / step;
        Blocks { nbx: along(w), nby: along(h), blk, step }
    }

    pub fn count(&self) -> usize {
        self.nbx * self.nby
    }

    /// Ce que chacun partage avec le suivant.
    pub fn overlap(&self) -> usize {
        self.blk - self.step
    }

    /// La largeur et la hauteur qu'ils couvrent. Il peut rester une marge à droite et en bas.
    pub fn covered(&self) -> (usize, usize) {
        (self.nbx * self.step + self.overlap(), self.nby * self.step + self.overlap())
    }

    /// Les blocs, de même taille, de ce qu'ils couvrent, réduit `level` fois de moitié.
    pub fn at_level(&self, level: usize) -> Blocks {
        let (w, h) = self.covered();
        Blocks::new(w >> level, h >> level, self.blk, self.overlap())
    }

    /// Le nombre d'images de la pyramide, de l'image entière à la plus petite où tienne un bloc :
    /// c'est ce que MAnalyse prend quand on lui demande `levels=0`.
    pub fn levels(&self) -> usize {
        (0..).take_while(|&level| self.at_level(level).count() > 0).count()
    }
}

/// Un clip de vecteurs : pour chaque image, un champ vers celle qui la suit de `delta` images, ou
/// qui la précède.
#[derive(Clone)]
pub struct VectorClip {
    pub node: Node<VectorField>,
    /// Vers l'image d'après. C'est `isb` dans MVTools, qui nomme « arrière » (*backward*) un
    /// vecteur qui ramène le contenu de l'image suivante.
    pub after: bool,
    pub delta: usize,
}

impl VectorClip {
    /// L'image où mènent les vecteurs de l'image n, si elle est dans le clip.
    pub fn reference(&self, n: usize) -> Option<usize> {
        neighbour(n, self.after, self.delta, self.node.len())
    }
}

/// L'image qui suit la n-ième de `delta` images, ou la précède, dans un clip de `len` images.
pub(super) fn neighbour(n: usize, after: bool, delta: usize, len: usize) -> Option<usize> {
    if after { Some(n + delta).filter(|&r| r < len) } else { n.checked_sub(delta) }
}

/// Les vecteurs d'une image.
#[derive(Clone, Debug)]
pub struct VectorField {
    pub blocks: Blocks,
    /// En combien de parts les vecteurs divisent un pixel : 1, 2 ou 4.
    pub pel: usize,
    /// Les réductions de la chroma, en largeur et en hauteur, si les SAD la comptent.
    pub chroma: Option<(usize, usize)>,
    /// La profondeur des images : les SAD se comptent dans leurs niveaux.
    pub depth: Depth,
    /// Faux quand le clip n'a pas d'image de ce côté.
    pub valid: bool,
    /// Un vecteur par bloc, rangée après rangée.
    pub mv: Vec<Mv>,
    /// Ceux des images réduites de la pyramide, de la plus grande à la plus petite. Seule la
    /// vérification les relit.
    pub coarser: Vec<Vec<Mv>>,
}

impl VectorField {
    /// Le champ d'une image sans voisine de ce côté : des vecteurs nuls, d'une SAD énorme, à chacun
    /// des `levels` niveaux (gopWriteDefaultToArray).
    pub fn without_neighbour(
        blocks: Blocks,
        levels: usize,
        pel: usize,
        chroma: Option<(usize, usize)>,
        depth: Depth,
    ) -> VectorField {
        let nowhere = Mv { x: 0, y: 0, sad: ((blocks.blk * blocks.blk) as i64) << depth.bits() };
        let field = |level: usize| filled(blocks.at_level(level).count(), nowhere);
        let coarser = (1..levels).map(field).collect();
        VectorField { blocks, pel, chroma, depth, valid: false, mv: field(0), coarser }
    }

    /// Le champ peut-il servir ? Non si l'image n'a pas de voisine, ou si la scène a changé : si
    /// plus de `thscd2` blocs sur 256 ont une SAD supérieure à `thscd1` (fgopIsUsable).
    pub fn usable(&self, thscd1: i64, thscd2: i64) -> bool {
        let most = self.scene_threshold(thscd1);
        let changed = || self.mv.iter().filter(|v| v.sad > most).count() as i64;
        self.valid && changed() <= thscd2 * self.mv.len() as i64 / 256
    }

    /// `thscd1` à l'échelle de ces blocs, puis de ces images (scaleThSCD).
    fn scene_threshold(&self, thscd1: i64) -> i64 {
        deepened(scaled(thscd1, self.blocks.blk, self.chroma), self.depth)
    }

    /// Le seuil de SAD d'un filtre, `thsad`, à la même échelle. MVTools ne la calcule que pour
    /// `thscd1`, et prend le même rapport, arrondis compris.
    pub fn thsad(&self, thsad: i64, thscd1: i64) -> i64 {
        thsad * self.scene_threshold(thscd1) / thscd1
    }
}

/// Un seuil de SAD, que l'on donne toujours pour la luma d'un bloc de 8 pixels de côté, ramené à un
/// bloc de `blk` pixels, et à sa chroma si l'on en donne les réductions.
pub(super) fn scaled(sad: i64, blk: usize, chroma: Option<(usize, usize)>) -> i64 {
    let luma = sad * (blk * blk) as i64 / 64;
    luma + chroma.map_or(0, |(xr, yr)| luma / (xr * yr) as i64 * 2)
}

/// Ce que devient un seuil de SAD, ou `lambda`, quand les pixels passent de 8 bits à `depth`. MVTools
/// suit le blanc : il multiplie par lui et divise par 255, ce qui fait 257 sur 16 bits, et non les 256
/// de `Depth::scale`.
pub(super) fn deepened(sad: i64, depth: Depth) -> i64 {
    (sad as f64 * f64::from(depth.peak()) / 255.0 + 0.5) as i64
}

/// Un champ dans la forme que MVTools attache à ses images (la propriété MVTools_vectors), pour
/// confronter les deux : la taille du tout, la validité, puis les niveaux, du plus grossier au plus
/// fin, chacun précédé de sa propre taille.
pub fn serialize_vectors(field: &VectorField) -> Vec<u8> {
    let mut out = vec![0; 4];
    out.extend(i32::from(field.valid).to_le_bytes());
    for vectors in field.coarser.iter().rev().chain([&field.mv]) {
        out.extend((4 + 16 * vectors.len() as i32).to_le_bytes());
        for v in vectors {
            out.extend(v.x.to_le_bytes());
            out.extend(v.y.to_le_bytes());
            out.extend(v.sad.to_le_bytes());
        }
    }
    let size = out.len() as i32;
    out[..4].copy_from_slice(&size.to_le_bytes());
    out
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// `n` vecteurs tirés au hasard, dont chaque coordonnée va de -range à range - 1, et des SAD de
    /// bloc.
    pub(in crate::mvtools) fn random_vectors(n: usize, range: i32, rng: &mut Lcg) -> Vec<Mv> {
        let mut vector = || {
            let [x, y] = [(); 2].map(|()| rng.below(2 * range as u64) as i32 - range);
            Mv { x, y, sad: rng.below(200_000) as i64 }
        };
        (0..n).map(|_| vector()).collect()
    }

    /// Une cassette, en blocs de 16 qui se recouvrent de moitié, se réduit cinq fois : la plus petite
    /// image n'a plus qu'un bloc.
    #[test]
    fn blocks_of_a_tape() {
        let blocks = Blocks::new(720, 576, 16, 8);
        assert_eq!((blocks.nbx, blocks.nby, blocks.levels()), (89, 71, 6));
        let smallest = blocks.at_level(5);
        assert_eq!((smallest.nbx, smallest.nby), (1, 1));
        assert_eq!(blocks.at_level(6).count(), 0);
        assert_eq!(Blocks::new(720, 576, 16, 0).nby, 36);
    }

    /// Les seuils suivent la taille des blocs, leur chroma, puis la profondeur, dans cet ordre.
    #[test]
    fn thresholds_follow_blocks_and_depth() {
        let field = |bits: u32| {
            let depth = Depth::new(bits).unwrap();
            VectorField::without_neighbour(Blocks::new(96, 64, 16, 8), 1, 2, Some((2, 2)), depth)
        };
        let thresholds = |bits: u32| (field(bits).scene_threshold(180), field(bits).thsad(640, 180));
        // 180 devient 720 pour un bloc de 16, et 1 080 avec la chroma.
        assert_eq!(thresholds(8), (1080, 3840));
        assert_eq!(thresholds(10), (4333, 15406));
        assert_eq!(thresholds(16), (1080 * 257, 3840 * 257));
        assert_eq!([8, 16].map(|bits| field(bits).mv[0].sad), [256 << 8, 256 << 16]);
        assert_eq!(deepened(-3, Depth::EIGHT), -2, "un seuil négatif perd un niveau, comme dans MVTools");
    }
}
