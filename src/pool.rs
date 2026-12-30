//! La réserve : la mémoire des plans dont on n'a plus besoin, gardée pour les suivants.
//!
//! À chaque image, une étape fait un plan et en oublie un autre, de la même taille. Quand on rend la
//! mémoire du premier au système pour lui demander aussitôt celle du second, il la reprend page par
//! page, et la redonne de même, chaque page remise à zéro. En 1080i, un huitième du temps s'y perdait.
//!
//! On garde donc les derniers blocs rendus, et ils resservent tels quels. Les logiciels de vidéo ont
//! presque tous leur réserve : AVBufferPool dans ffmpeg, MemoryUse dans VapourSynth.

use std::collections::VecDeque;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::panic::resume_unwind;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// La réserve garde moins d'un quart de ce qui sert. Elle se vide ainsi avec le dernier film : un
/// logiciel de montage, qui ne quitte pas le greffon de la journée, retrouve toute sa mémoire.
const SHARE: usize = 4;

/// Un nombre dont les plans passent par une réserve, la même pour tous.
pub trait Pooled: Copy + Default + 'static {
    fn pool() -> &'static Pool<Self>;
}

macro_rules! pooled {
    ($($t:ty)*) => {$(
        impl Pooled for $t {
            fn pool() -> &'static Pool<$t> {
                static POOL: Pool<$t> = Pool::new();
                &POOL
            }
        }
    )*};
}

// Les pixels, et ce que zimg calcule entre ses deux passes.
pooled!(u8 u16 i16);

/// Des blocs de mémoire où ranger des nombres.
pub struct Pool<T>(Mutex<Blocks<T>>);

struct Blocks<T> {
    /// Ceux qui attendent, vides, du plus anciennement rendu au plus récent.
    idle: VecDeque<Vec<T>>,
    /// Combien de nombres y tiendraient.
    waiting: usize,
    /// Combien tiennent dans les blocs qui servent.
    lent: usize,
}

impl<T> Pool<T> {
    const fn new() -> Self {
        Pool(Mutex::new(Blocks { idle: VecDeque::new(), waiting: 0, lent: 0 }))
    }

    /// De la place pour `n` nombres : le dernier bloc rendu de cette taille, dont le cache du processeur
    /// garde peut-être encore une partie, ou un bloc neuf.
    pub fn room(&self, n: usize) -> Vec<T> {
        let mut blocks = self.blocks();
        let last = blocks.idle.iter().rposition(|block| block.capacity() == n);
        let found = last.and_then(|i| blocks.idle.remove(i));
        blocks.waiting -= found.as_ref().map_or(0, Vec::capacity);
        drop(blocks);
        found.unwrap_or_else(|| new_block(n))
    }

    /// Rend au système les blocs qui attendent.
    fn empty(&self) {
        let mut blocks = self.blocks();
        let idle = std::mem::take(&mut blocks.idle);
        blocks.waiting = 0;
        drop(blocks);
        drop(idle);
    }

    /// Note qu'un bloc sert, d'où qu'il vienne.
    fn lend(&self, block: &Vec<T>) {
        self.blocks().lent += block.capacity();
    }

    /// Reprend un bloc qui a servi. S'il y en a trop, les plus anciens s'en vont : une taille dont on ne
    /// se sert plus finit ainsi par disparaître.
    fn take_back(&self, mut block: Vec<T>) {
        block.clear();
        let mut surplus = Vec::new();
        let mut blocks = self.blocks();
        blocks.lent -= block.capacity();
        blocks.waiting += block.capacity();
        blocks.idle.push_back(block);
        while blocks.waiting >= blocks.lent / SHARE {
            let Some(oldest) = blocks.idle.pop_front() else { break };
            blocks.waiting -= oldest.capacity();
            surplus.push(oldest);
        }
        // Le système prend son temps pour les reprendre : les autres fils n'ont pas à l'attendre.
        drop(blocks);
    }

    fn blocks(&self) -> MutexGuard<'_, Blocks<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Ce que dit la panique d'un calcul à qui la mémoire a manqué.
pub const NO_ROOM: &str = if cfg!(target_pointer_width = "32") {
    "not enough memory: this video needs more than a 32-bit program can have. Use the 64-bit version."
} else {
    "not enough memory"
};

/// Un bloc neuf.
///
/// `Vec::with_capacity` arrêterait net le programme quand la mémoire manque, et avec lui le logiciel de montage où l'on
/// travaille depuis une heure. Une panique se rattrape : le greffon recommence avec moins d'images de front (`hosted`)
/// ou, s'il n'y peut rien, dit ce qui manque à son hôte, qui garde la main. Celle-ci ne s'annonce donc pas d'elle-même,
/// comme le font les autres.
fn new_block<T>(n: usize) -> Vec<T> {
    let spared = || {
        // Ce que la réserve gardait fera peut-être l'affaire.
        u8::pool().empty();
        u16::pool().empty();
        i16::pool().empty();
        take(n)
    };
    take(n).or_else(spared).unwrap_or_else(|| resume_unwind(Box::new(NO_ROOM)))
}

/// Le bloc, si le système l'a, et si l'hôte n'en est pas trop à l'étroit.
///
/// Un programme de 32 bits n'a que 2 Go d'adresses, 4 s'il les demande, et nous les partageons avec lui : on lui en
/// laisse 256 Mo, car il ne saurait peut-être pas, lui, se passer de ce qu'il veut. En deçà, on ne prend plus que ce
/// qui ne lui ôte rien : une place déjà rendue, que Windows gardait sous la main.
fn take<T>(n: usize) -> Option<Vec<T>> {
    const LEFT_TO_THE_HOST: u64 = 256 << 20;
    let (mut block, before) = (Vec::new(), free_addresses());
    block.try_reserve_exact(n).ok()?;
    let after = free_addresses();
    (after >= LEFT_TO_THE_HOST.min(before)).then_some(block)
}

/// Combien d'octets un programme de 32 bits peut encore adresser.
#[cfg(all(windows, target_pointer_width = "32"))]
fn free_addresses() -> u64 {
    /// MEMORYSTATUSEX, dans l'API de Windows. Des adresses : combien il y en a, et combien sont libres.
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        size: u32,
        load: u32,
        physical: [u64; 2],
        page_file: [u64; 2],
        addresses: [u64; 2],
        extended: u64,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
    }

    let mut status = Status { size: size_of::<Status>() as u32, ..Status::default() };
    // SAFETY : Windows ne remplit que cette structure, dont on lui dit la taille.
    let known = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    if known { status.addresses[1] } else { u64::MAX }
}

/// En 64 bits, les adresses ne manquent pas : seul le système sait s'il a encore de la mémoire.
#[cfg(not(all(windows, target_pointer_width = "32")))]
fn free_addresses() -> u64 {
    u64::MAX
}

/// Les pixels d'un plan, qui se lisent comme une tranche. Quand plus personne ne s'en sert, leur
/// mémoire retourne à la réserve.
pub struct Pixels<T> {
    values: Vec<T>,
    /// Par où elle y retourne. Rust ne laisse pas `Drop` poser une condition que le type ne pose pas, et
    /// il aurait fallu écrire `Pooled` partout où se trouve un plan. Le bloc emporte donc son chemin,
    /// comme l'AVBuffer de ffmpeg.
    give_back: fn(Vec<T>),
}

impl<T: Pooled> From<Vec<T>> for Pixels<T> {
    fn from(values: Vec<T>) -> Self {
        T::pool().lend(&values);
        Pixels { values, give_back: |block| T::pool().take_back(block) }
    }
}

impl<T> Drop for Pixels<T> {
    fn drop(&mut self) {
        (self.give_back)(std::mem::take(&mut self.values));
    }
}

impl<T: Pooled> Clone for Pixels<T> {
    fn clone(&self) -> Self {
        let mut copy = T::pool().room(self.len());
        copy.extend_from_slice(self);
        copy.into()
    }
}

impl<T> Deref for Pixels<T> {
    type Target = [T];

    #[inline(always)]
    fn deref(&self) -> &[T] {
        &self.values
    }
}

impl<T> DerefMut for Pixels<T> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.values
    }
}

impl<T: PartialEq> PartialEq for Pixels<T> {
    fn eq(&self, other: &Self) -> bool {
        self.values == other.values
    }
}

impl<T: fmt::Debug> fmt::Debug for Pixels<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.values.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plane::Plane;

    // Une réserve que les autres essais, qui tournent en même temps, n'emploient pas.
    pooled!(i64);

    fn state() -> (usize, usize) {
        let blocks = i64::pool().blocks();
        assert_eq!(blocks.idle.iter().map(Vec::capacity).sum::<usize>(), blocks.waiting);
        (blocks.lent, blocks.waiting)
    }

    #[test]
    fn a_plane_leaves_its_memory_to_the_next() {
        let plane = |value| Plane::<i64>::filled(8, 4, value);
        let mut film: Vec<Plane<i64>> = (0..12).map(plane).collect();
        assert_eq!(state(), (12 * 32, 0));

        // Deux plans qui partagent leurs pixels n'ont qu'un bloc, rendu avec le second.
        let shared = film[11].clone();
        let address = film.pop().unwrap().data.as_ptr();
        assert_eq!(state(), (12 * 32, 0));
        drop(shared);
        assert_eq!(state(), (11 * 32, 32));

        // Il ne sert pas à un plan plus petit, mais au premier de sa taille, une copie comprise.
        let small = Plane::<i64>::filled(4, 4, 0);
        assert_ne!(small.data.as_ptr(), address);
        let mut copy = film[3].clone();
        copy.data_mut()[5] = 50;
        assert_eq!(copy.data.as_ptr(), address);
        assert_eq!((film[3].get(5, 0), copy.get(5, 0), copy.get(6, 0)), (3, 50, 3));
        assert_eq!(state(), (12 * 32 + 16, 0));

        // La réserve garde moins d'un quart de ce qui sert, et rien quand le film est fini.
        drop((small, copy));
        while film.pop().is_some() {
            let (lent, waiting) = state();
            assert!(waiting < lent / SHARE || (lent, waiting) == (0, 0), "{waiting} pour {lent}");
        }
        assert!(film.is_empty() && i64::pool().blocks().idle.is_empty());
    }

    /// Un bloc que nul système n'a : une panique, que l'hôte rattrape, et non la fin du programme.
    #[test]
    fn a_block_too_large_is_a_panic_and_nothing_more() {
        let panic = std::panic::catch_unwind(|| new_block::<u8>(isize::MAX as usize)).unwrap_err();
        assert_eq!(crate::hosted::reason(&*panic), NO_ROOM);
    }
}
