//! Linux et macOS.

use std::ffi::{c_int, c_long};

pub fn installed() -> Option<u64> {
    // _SC_PAGESIZE et _SC_PHYS_PAGES : ce que pèse une page de mémoire, et combien la machine en a. Chaque système
    // numérote ces questions à sa façon.
    let questions: [c_int; 2] = if cfg!(target_os = "macos") {
        [29, 200]
    } else if cfg!(target_os = "linux") {
        [30, 85]
    } else {
        return None;
    };
    // SAFETY : à une question, un nombre.
    let [page, pages] = questions.map(|question| u64::try_from(unsafe { sysconf(question) }).ok());
    page?.checked_mul(pages?)
}

/// Ces systèmes promettent toujours, et tuent le programme quand ils ne peuvent plus tenir : il n'y a rien à leur
/// demander.
pub fn fit(_bytes: u64) -> bool {
    true
}

unsafe extern "C" {
    fn sysconf(question: c_int) -> c_long;
}
