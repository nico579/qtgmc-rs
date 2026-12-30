//! D'où vient la mémoire d'un greffon Windows de 32 bits.
//!
//! Il partage avec son hôte les adresses d'un seul programme, et lui doit deux politesses : ne pas toucher à sa part
//! (`fit`), et lui rendre pour de bon ce qu'il rend. Voici la seconde.

use super::system::{READ_AND_WRITE, RELEASE, RESERVE_AND_COMMIT, VirtualAlloc, VirtualFree};
use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;

/// À partir de combien d'octets un bloc vient droit de Windows, qui donne les adresses par 64 Ko.
const LARGE: usize = 64 << 10;

/// D'où vient la mémoire : les petits blocs du tas, comme d'ordinaire, et les grands tout droit de Windows.
///
/// Ce tas garde pour une autre fois les blocs qu'on lui rend, sauf s'ils dépassent 508 Ko. Or les plans d'une cassette
/// sont tous plus petits, et la chroma d'un film de 1080 lignes l'est de peu. L'hôte ne retrouverait pas ses adresses,
/// et nous ne saurions jamais combien il en reste. Sous Linux, `malloc` prend la même précaution dès 128 Ko.
struct Memory;

#[global_allocator]
static MEMORY: Memory = Memory;

// SAFETY : la taille d'un bloc dit qui l'a donné, donc à qui le rendre, et elle ne change pas tant qu'il vit. Pour
// l'agrandir, Rust en prend un autre à l'aide de ces deux fonctions, et y recopie le premier.
unsafe impl GlobalAlloc for Memory {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() < LARGE {
            unsafe { System.alloc(layout) }
        } else {
            unsafe { VirtualAlloc(null_mut(), layout.size(), RESERVE_AND_COMMIT, READ_AND_WRITE) }.cast()
        }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if layout.size() < LARGE {
            unsafe { System.dealloc(block, layout) };
        } else {
            unsafe { VirtualFree(block.cast(), 0, RELEASE) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un grand bloc commence là où commence une part de Windows ; dans le tas, un en-tête le précède.
    #[test]
    fn a_large_block_comes_straight_from_windows() {
        for size in [LARGE, 3 * LARGE + 1, 720 * 576] {
            let mut block = vec![7u8; size];
            assert!(block.as_ptr().addr().is_multiple_of(LARGE), "{size}");
            block.extend([1, 2, 3]);
            assert!(block.as_ptr().addr().is_multiple_of(LARGE) && block[..size] == vec![7u8; size]);
        }
    }
}
