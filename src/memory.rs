//! Ce que la machine a de mémoire, et ce qu'il faut en laisser.
//!
//! Le programme `qtgmc` est chez lui. Un greffon, non : s'il prend tout, c'est son hôte qui tombe, avec le montage
//! auquel on travaille depuis une heure. Il règle donc son avance sur la mémoire de la machine ([`installed`]), et
//! s'arrête avant d'avoir pris la dernière ([`fit`]).

#[cfg(all(windows, target_pointer_width = "32"))]
mod heap;
#[cfg(not(windows))]
#[path = "memory/unix.rs"]
mod system;
#[cfg(windows)]
#[path = "memory/windows.rs"]
mod system;

/// Combien d'octets de mémoire vive a la machine, si elle le dit.
pub fn installed() -> Option<u64> {
    system::installed()
}

/// Peut-on prendre `bytes` octets de plus, et en laisser assez à l'hôte ?
///
/// Il en faut aussi pour nous. À nos grands blocs, un refus se rattrape (`pool::new_block`) ; mais quand il n'y a plus
/// de place pour un petit, Rust arrête net le programme.
pub fn fit(bytes: usize) -> bool {
    system::fit(bytes as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_machine_says_what_memory_it_has() {
        // Là où se compile Rust, il y a au moins un gigaoctet ; et nulle part encore un million.
        let bytes = installed().unwrap();
        assert!((1 << 30..1 << 50).contains(&bytes), "{bytes} octets");
    }

    #[test]
    fn a_plane_fits_and_the_whole_world_does_not() {
        assert!(fit(720 * 576));
        #[cfg(windows)]
        assert!(!fit(usize::MAX));
    }
}
