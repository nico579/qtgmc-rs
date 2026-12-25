//! Des flottants rangés au début d'une ligne de cache.
//!
//! Le processeur lit la mémoire par lignes de 64 octets. Un registre AVX en prend 32 : posé de
//! travers, un sur deux enjamberait deux lignes et coûterait deux lectures, dans des boucles que leurs
//! lectures limitent déjà. Or l'allocateur de Windows n'aligne que sur 16 octets.

use std::ops::{Deref, DerefMut};

#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct CacheLine([f32; 16]);

pub struct Aligned {
    lines: Vec<CacheLine>,
    len: usize,
}

impl Aligned {
    pub fn zeros(len: usize) -> Aligned {
        Aligned { lines: vec![CacheLine([0.0; 16]); len.div_ceil(16)], len }
    }
}

impl Deref for Aligned {
    type Target = [f32];

    fn deref(&self) -> &[f32] {
        // SAFETY : les lignes se suivent, chacune un tableau de 16 f32 sans remplissage, et elles en
        // tiennent au moins `len`.
        unsafe { std::slice::from_raw_parts(self.lines.as_ptr().cast(), self.len) }
    }
}

impl DerefMut for Aligned {
    fn deref_mut(&mut self) -> &mut [f32] {
        // SAFETY : de même, et `self` est emprunté pour nous seuls.
        unsafe { std::slice::from_raw_parts_mut(self.lines.as_mut_ptr().cast(), self.len) }
    }
}
