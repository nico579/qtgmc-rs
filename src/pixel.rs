//! Ce que vaut un pixel : un octet, ou deux.
//!
//! Un octet compte 256 niveaux, de 0, le noir, à 255, le blanc. Presque toutes les vidéos s'en
//! contentent, et l'œil aussi, de justesse : dans un ciel ou dans un fondu, il voit parfois les
//! marches. Les caméras et les logiciels de montage en comptent donc davantage, 1 024 sur 10 bits,
//! jusqu'à 65 536 sur 16, et le pixel occupe alors deux octets.
//!
//! Chaque filtre s'écrit une seule fois, pour un `Pixel` quelconque, et le compilateur en fait deux
//! versions. Celle des octets garde ses calculs sur 16 bits, où une instruction en mène deux fois plus
//! que sur 32 (`Pixel::Wide`), et ses noyaux écrits à la main (`Pixel::bytes`).
//!
//! De la profondeur elle-même, un filtre n'a que trois choses à savoir, et `Depth` les dit : où est le
//! blanc, où est le milieu, et combien vaut un niveau de 8 bits.

use crate::pool::Pooled;
use std::any::Any;
use std::fmt::Debug;
use std::ops::{Add, BitAnd, Div, Mul, Shl, Shr, Sub};

/// La profondeur d'une vidéo : le nombre de bits de ses pixels, de 8 à 16.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Depth(u32);

impl Depth {
    pub const EIGHT: Depth = Depth(8);
    pub const SIXTEEN: Depth = Depth(16);

    /// `None` si aucun pixel ne se compte sur `bits` bits.
    pub fn new(bits: u32) -> Option<Depth> {
        (8..=16).contains(&bits).then_some(Depth(bits))
    }

    #[inline(always)]
    pub fn bits(self) -> u32 {
        self.0
    }

    /// Combien d'octets prend un pixel.
    pub fn bytes(self) -> usize {
        self.0.div_ceil(8) as usize
    }

    /// Le blanc : 255 sur 8 bits, 1 023 sur 10.
    #[inline(always)]
    pub fn peak(self) -> i32 {
        (1 << self.0) - 1
    }

    /// Le milieu, 128 sur 8 bits : le gris de la chroma, et ce qui tient lieu de zéro quand on range
    /// une différence dans une image.
    #[inline(always)]
    pub fn neutral(self) -> i32 {
        1 << (self.0 - 1)
    }

    /// `levels` niveaux de 8 bits, dans cette profondeur. C'est ainsi que se donnent tous les seuils
    /// du script.
    ///
    /// havsfunc multiplie par le blanc et divise par 255, ce qui fait 257 sur 16 bits quand le milieu,
    /// lui, s'est déplacé de 256 : un seuil autour du milieu n'est plus d'aplomb. On compte ici comme
    /// se déplace le milieu, et une vidéo portée de 8 à 16 bits revient comme elle serait revenue.
    #[inline(always)]
    pub fn scale(self, levels: i32) -> i32 {
        levels << (self.0 - 8)
    }
}

/// Un entier assez large pour les petites sommes de pixels, seize au plus, et pour leurs différences.
pub trait Wide:
    Copy
    + Default
    + Ord
    + Send
    + Sync
    + 'static
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + BitAnd<Output = Self>
    + Shl<u32, Output = Self>
    + Shr<u32, Output = Self>
{
    /// Un entier qu'on sait tenir dans celui-ci.
    fn new(v: i32) -> Self;
    fn int(self) -> i32;

    /// Cette ligne, si ses entiers n'ont que 16 bits (voir `Pixel::bytes`).
    fn shorts_mut(row: &mut [Self]) -> Option<&mut [i16]>;
}

impl Wide for i16 {
    #[inline(always)]
    fn new(v: i32) -> i16 {
        v as i16
    }

    #[inline(always)]
    fn int(self) -> i32 {
        self.into()
    }

    #[inline(always)]
    fn shorts_mut(row: &mut [i16]) -> Option<&mut [i16]> {
        Some(row)
    }
}

impl Wide for i32 {
    #[inline(always)]
    fn new(v: i32) -> i32 {
        v
    }

    #[inline(always)]
    fn int(self) -> i32 {
        self
    }

    #[inline(always)]
    fn shorts_mut(_row: &mut [i32]) -> Option<&mut [i16]> {
        None
    }
}

/// Un entier sans signe assez large pour ajouter 256 pixels, ou des pixels dont les poids font 256 au
/// total.
pub trait Sum:
    Copy + Default + Debug + Ord + Send + Sync + 'static + Add<Output = Self> + Shr<u32, Output = Self>
{
    /// Un nombre qu'on sait tenir dans celui-ci.
    fn new(v: u32) -> Self;
    fn get(self) -> u32;
    fn real(self) -> f32;

    /// L'addition de MVTools, qui sur 16 bits s'arrête au plus grand nombre possible au lieu de repartir
    /// de zéro.
    fn plus(self, v: u32) -> Self;
}

impl Sum for u16 {
    #[inline(always)]
    fn new(v: u32) -> u16 {
        v as u16
    }

    #[inline(always)]
    fn get(self) -> u32 {
        self.into()
    }

    #[inline(always)]
    fn real(self) -> f32 {
        self.into()
    }

    #[inline(always)]
    fn plus(self, v: u32) -> u16 {
        self.saturating_add(v as u16)
    }
}

impl Sum for u32 {
    #[inline(always)]
    fn new(v: u32) -> u32 {
        v
    }

    #[inline(always)]
    fn get(self) -> u32 {
        self
    }

    /// Le processeur convertit bien plus vite un entier signé, et ces sommes n'ont que 24 bits.
    #[inline(always)]
    fn real(self) -> f32 {
        self as i32 as f32
    }

    #[inline(always)]
    fn plus(self, v: u32) -> u32 {
        self + v
    }
}

/// Un pixel : `u8` sur 8 bits, `u16` au-delà.
pub trait Pixel: Pooled + Ord + Debug + Send + Sync {
    /// `i16` pour un octet, `i32` pour deux.
    type Wide: Wide;
    /// `u16` pour un octet, `u32` pour deux.
    type Sum: Sum + From<Self>;

    /// La profondeur, telle que le type la connaît. Un octet compte 8 bits, quoi qu'on en dise : le
    /// compilateur le sait donc aussi, et ses calculs ne changent pas de ceux qu'on écrirait pour lui.
    fn depth(told: Depth) -> Depth;

    /// Un nombre qu'on sait être celui d'un pixel.
    fn new(v: i32) -> Self;
    fn int(self) -> i32;
    fn wide(self) -> Self::Wide;
    fn real(self) -> f32;

    /// L'écart de deux pixels, sans son signe.
    fn abs_diff(self, other: Self) -> Self;

    /// Ces lignes, si ce sont des octets : les noyaux écrits à la main ne prennent qu'eux. La réponse
    /// ne dépend que du type, et le compilateur ne garde que la branche qui convient.
    fn bytes<const N: usize>(rows: [&[Self]; N]) -> Option<[&[u8]; N]>;

    /// De même, une ligne où écrire.
    fn bytes_mut(row: &mut [Self]) -> Option<&mut [u8]>;

    /// `new`, d'un entier plus ou moins large.
    #[inline(always)]
    fn narrow(v: impl Wide) -> Self {
        Self::new(v.int())
    }

    /// Le pixel le plus proche de `v`, qui peut dépasser le noir ou le blanc.
    #[inline(always)]
    fn bounded<W: Wide>(v: W, depth: Depth) -> Self {
        Self::narrow(v.max(W::default()).min(W::new(Self::depth(depth).peak())))
    }

    /// Combien de valeurs ce type peut prendre, quelle que soit la profondeur.
    const VALUES: usize = 1 << (8 * size_of::<Self>());

    /// Ce que rend `f` de chacune de ces valeurs : pour un filtre qui ne regarde qu'un pixel à la fois,
    /// et qu'on appliquera avec `Plane::look_up`.
    fn table(f: impl Fn(i32) -> Self) -> Vec<Self> {
        (0..Self::VALUES as i32).map(f).collect()
    }
}

impl Pixel for u8 {
    type Wide = i16;
    type Sum = u16;

    #[inline(always)]
    fn depth(_told: Depth) -> Depth {
        Depth::EIGHT
    }

    #[inline(always)]
    fn new(v: i32) -> u8 {
        v as u8
    }

    #[inline(always)]
    fn int(self) -> i32 {
        self.into()
    }

    #[inline(always)]
    fn wide(self) -> i16 {
        self.into()
    }

    #[inline(always)]
    fn real(self) -> f32 {
        self.into()
    }

    #[inline(always)]
    fn abs_diff(self, other: u8) -> u8 {
        u8::abs_diff(self, other)
    }

    #[inline(always)]
    fn bytes<const N: usize>(rows: [&[u8]; N]) -> Option<[&[u8]; N]> {
        Some(rows)
    }

    #[inline(always)]
    fn bytes_mut(row: &mut [u8]) -> Option<&mut [u8]> {
        Some(row)
    }
}

impl Pixel for u16 {
    type Wide = i32;
    type Sum = u32;

    #[inline(always)]
    fn depth(told: Depth) -> Depth {
        told
    }

    #[inline(always)]
    fn new(v: i32) -> u16 {
        v as u16
    }

    #[inline(always)]
    fn int(self) -> i32 {
        self.into()
    }

    #[inline(always)]
    fn wide(self) -> i32 {
        self.into()
    }

    #[inline(always)]
    fn real(self) -> f32 {
        self.into()
    }

    #[inline(always)]
    fn abs_diff(self, other: u16) -> u16 {
        u16::abs_diff(self, other)
    }

    #[inline(always)]
    fn bytes<const N: usize>(_rows: [&[u16]; N]) -> Option<[&[u8]; N]> {
        None
    }

    #[inline(always)]
    fn bytes_mut(_row: &mut [u16]) -> Option<&mut [u8]> {
        None
    }
}

/// `v`, sous l'autre nom de son type : `Plane<P>` et `Plane<u8>` n'en font qu'un quand le pixel est un
/// octet. Un filtre générique passe par là pour confier ses plans, ou demander une fonction, à un morceau
/// du programme qui n'est écrit que pour les octets. `None` si ce sont vraiment deux types : la réponse
/// est connue dès la compilation.
#[inline]
pub(crate) fn recast<A: 'static, B: 'static>(v: A) -> Option<B> {
    (&mut Some(v) as &mut dyn Any).downcast_mut::<Option<B>>()?.take()
}

/// De même, sans le prendre.
#[inline]
pub(crate) fn recast_ref<A: 'static, B: 'static>(v: &A) -> Option<&B> {
    (v as &dyn Any).downcast_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_goes_by_its_two_names() {
        assert_eq!(recast::<Vec<u8>, Vec<u8>>(vec![1, 2]), Some(vec![1u8, 2]));
        assert_eq!(recast::<Vec<u16>, Vec<u8>>(vec![1, 2]), None);
        assert_eq!((recast_ref::<u16, u16>(&7), recast_ref::<u16, u8>(&7)), (Some(&7), None));
    }

    #[test]
    fn depths_say_white_middle_and_scale() {
        let said = |bits| {
            let depth = Depth::new(bits).unwrap();
            (depth.peak(), depth.neutral(), depth.scale(3))
        };
        assert_eq!([8, 10, 16].map(said), [(255, 128, 3), (1023, 512, 12), (65535, 32768, 768)]);
        assert_eq!([7, 17].map(Depth::new), [None, None]);
        // Un octet ne croit que lui-même.
        let ten = Depth::new(10).unwrap();
        assert_eq!((u8::depth(ten), u16::depth(ten)), (Depth::EIGHT, ten));
        assert_eq!((u8::bounded(-3i16, ten), u8::bounded(700, ten)), (0, 255));
        assert_eq!((u16::bounded(-3, ten), u16::bounded(700, ten), u16::bounded(2000, ten)), (0, 700, 1023));
        assert_eq!((u8::table(Pixel::new).len(), u16::table(Pixel::new).len()), (256, 65536));
    }
}
