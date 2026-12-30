//! Les adresses d'un programme Windows de 32 bits.
//!
//! Il en a pour 2 Go, 4 s'il les demande, quelle que soit la mémoire de la machine, et un greffon les partage avec son
//! hôte. Il lui doit deux politesses : ne pas toucher à sa part, et lui rendre pour de bon ce qu'il rend.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::c_void;
use std::ptr::null_mut;

/// La part de l'hôte. Il ne saurait peut-être pas, lui, se passer de ce qu'il veut.
const LEFT_TO_THE_HOST: u64 = 256 << 20;

/// À partir de combien d'octets un bloc vient droit de Windows, qui donne les adresses par 64 Ko.
const LARGE: usize = 64 << 10;

/// Peut-on prendre `bytes` octets de plus sans toucher à la part de l'hôte ?
pub fn fit(bytes: usize) -> bool {
    let mut status = Status { size: size_of::<Status>() as u32, ..Status::default() };
    // SAFETY : Windows ne remplit que cette structure, dont on lui dit la taille.
    let known = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    !known || status.addresses[1] >= LEFT_TO_THE_HOST + bytes as u64
}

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
        const RESERVE_AND_COMMIT: u32 = 0x3000;
        const READ_AND_WRITE: u32 = 4;
        if layout.size() < LARGE {
            unsafe { System.alloc(layout) }
        } else {
            unsafe { VirtualAlloc(null_mut(), layout.size(), RESERVE_AND_COMMIT, READ_AND_WRITE) }.cast()
        }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        const RELEASE: u32 = 0x8000;
        if layout.size() < LARGE {
            unsafe { System.dealloc(block, layout) };
        } else {
            unsafe { VirtualFree(block.cast(), 0, RELEASE) };
        }
    }
}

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
    fn VirtualAlloc(address: *mut c_void, size: usize, kind: u32, protection: u32) -> *mut c_void;
    fn VirtualFree(address: *mut c_void, size: usize, kind: u32) -> i32;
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
