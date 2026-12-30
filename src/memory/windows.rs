//! Windows.

use std::ffi::c_void;
use std::ptr::null_mut;

pub fn installed() -> Option<u64> {
    status().map(|status| status.physical[0])
}

/// La part de l'hôte. Il ne saurait peut-être pas, lui, se passer de ce qu'il veut.
const LEFT_TO_THE_HOST: u64 = 256 << 20;

/// Deux choses peuvent manquer. D'abord les adresses : un programme de 32 bits en a pour 2 Go, 4 s'il les demande,
/// quelle que soit la mémoire de la machine. Ensuite la mémoire elle-même, vive ou dans le fichier d'échange, que
/// Windows partage entre tous les programmes.
pub fn fit(bytes: u64) -> bool {
    let wanted = bytes.saturating_add(LEFT_TO_THE_HOST);
    status().is_none_or(|status| {
        status.addresses[1] >= wanted && (status.memory[1] >= wanted || could_give(wanted as usize))
    })
}

/// Le compteur ne dit que la limite du moment, et Windows la repousse tant qu'il peut agrandir le fichier d'échange.
/// Quand elle est proche, on lui demande donc un bloc pour de bon, et on le rend aussitôt.
fn could_give(bytes: usize) -> bool {
    // SAFETY : un bloc neuf, où l'on n'écrit rien, et qu'on rend tel quel.
    unsafe {
        let block = VirtualAlloc(null_mut(), bytes, RESERVE_AND_COMMIT, READ_AND_WRITE);
        !block.is_null() && VirtualFree(block, 0, RELEASE) != 0
    }
}

/// MEMORYSTATUSEX, dans l'API de Windows : à chaque fois, combien il y en a, et combien il en reste. `memory` compte
/// aussi le fichier d'échange, d'où le nom de `ullAvailPageFile` qu'y porte le reste.
#[repr(C)]
#[derive(Default)]
struct Status {
    size: u32,
    load: u32,
    physical: [u64; 2],
    memory: [u64; 2],
    addresses: [u64; 2],
    extended: u64,
}

fn status() -> Option<Status> {
    let mut status = Status { size: size_of::<Status>() as u32, ..Status::default() };
    // SAFETY : Windows ne remplit que cette structure, dont on lui dit la taille.
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status)
}

pub const RESERVE_AND_COMMIT: u32 = 0x3000;
pub const READ_AND_WRITE: u32 = 4;
pub const RELEASE: u32 = 0x8000;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
    pub fn VirtualAlloc(address: *mut c_void, size: usize, kind: u32, protection: u32) -> *mut c_void;
    pub fn VirtualFree(address: *mut c_void, size: usize, kind: u32) -> i32;
}
