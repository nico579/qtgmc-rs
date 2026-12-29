//! qtgmc en greffon, dans un programme qui n'est pas le sien.
//!
//! Un seul fichier, et une porte par famille de programmes : chacun cherche la sienne par son nom, et ne voit pas les
//! autres.
//!
//! - [`ofx`] : les logiciels de montage et d'effets qui parlent OpenFX (DaVinci Resolve, Vegas, Natron...) ;
//! - [`avisynth`] : AviSynth+, sous Windows, d'où viennent TempGaussMC et QTGMC ;
//! - [`vapoursynth`] : VapourSynth, d'où vient la version de havsfunc, celle que nous portons ;
//! - [`virtualdub`] : VirtualDub2, sous Windows, où beaucoup nettoient encore leurs cassettes.
//!
//! Derrière ces portes, il n'y a qu'un travail : celui de [`qtgmc::hosted`]. Les portes traduisent. Elles veillent
//! aussi à ce qu'une erreur de notre part n'emporte pas le programme qui nous héberge.

#[cfg(windows)]
mod avisynth;
mod ofx;
#[cfg(test)]
mod sample;
mod vapoursynth;
#[cfg(windows)]
mod virtualdub;

use qtgmc::hosted::reason;
use qtgmc::pixel::Pixel;
use qtgmc::plane::Plane;
use qtgmc::qtgmc::Params;
use std::ffi::{CStr, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Once;

/// Les préréglages, du plus soigné au plus rapide, pour les menus.
const PRESETS: [&CStr; 11] = [
    c"Placebo",
    c"Very Slow",
    c"Slower",
    c"Slow",
    c"Medium",
    c"Fast",
    c"Faster",
    c"Very Fast",
    c"Super Fast",
    c"Ultra Fast",
    c"Draft",
];

/// Les mots d'une suite de réglages, écrits comme sur la ligne de commande : `TR2=3 Sharpness=0.8`. Une valeur qui
/// contient un espace se met entre guillemets.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    let is_gap = move |c: char| {
        quoted ^= c == '"';
        !quoted && (c.is_whitespace() || c == ',' || c == ';')
    };
    text.split(is_gap).filter(|word| !word.is_empty())
}

fn read_settings(text: &str, p: &mut Params) -> Result<(), String> {
    for word in words(text) {
        let (key, value) = word.split_once('=').ok_or_else(|| format!("expected Key=Value: {word}"))?;
        p.set(key.trim(), value.trim_matches('"'))?;
    }
    Ok(())
}

/// Une panique ne doit pas remonter chez l'hôte, qui ne saurait qu'en faire : elle devient une erreur.
fn guarded<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|panic| Err(reason(&*panic)))
}

/// Un plan de l'hôte, recopié.
///
/// # Safety
/// `from` donne `h` lignes de `w` pixels de type `P`, à `stride` octets l'une de l'autre.
unsafe fn copy_in<P: Pixel>(from: *const u8, stride: isize, (w, h): (usize, usize)) -> Plane<P> {
    Plane::from_rows(w, h, |y, row: &mut [P]| {
        // Octet par octet : on ne demande pas aux pixels de l'hôte de tomber sur une adresse paire.
        unsafe { from.offset(y as isize * stride).copy_to_nonoverlapping(row.as_mut_ptr().cast(), size_of_val(row)) };
    })
}

/// Un des nôtres, dans la mémoire de l'hôte.
///
/// # Safety
/// `to` a la place de ce plan, ses lignes à `stride` octets l'une de l'autre, et personne d'autre n'y touche.
unsafe fn copy_out<P: Pixel>(plane: &Plane<P>, to: *mut u8, stride: isize) {
    for y in 0..plane.h {
        let row = plane.row(y);
        unsafe { to.offset(y as isize * stride).copy_from_nonoverlapping(row.as_ptr().cast(), size_of_val(row)) };
    }
}

/// Empêche l'hôte de nous décharger. Il en a le droit, mais nos fils de calcul continueraient un instant dans un code
/// qui n'est plus là, et il tomberait avec eux.
fn stay_loaded() {
    static ONCE: Once = Once::new();
    ONCE.call_once(library::pin);
}

#[cfg(windows)]
mod library {
    use super::*;
    use std::ptr::null_mut;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleExW(flags: u32, address: *const c_void, module: *mut *mut c_void) -> i32;
    }

    pub fn pin() {
        const PIN: u32 = 1;
        const FROM_ADDRESS: u32 = 4;
        let mut module = null_mut();
        // SAFETY : l'adresse d'une fonction de cette bibliothèque-ci.
        unsafe { GetModuleHandleExW(PIN | FROM_ADDRESS, pin as fn() as *const c_void, &mut module) };
    }
}

#[cfg(unix)]
mod library {
    use super::*;
    use std::ffi::{c_char, c_int};
    use std::ptr::{null, null_mut};

    #[repr(C)]
    struct Found {
        file: *const c_char,
        base: *mut c_void,
        symbol: *const c_char,
        address: *mut c_void,
    }

    unsafe extern "C" {
        fn dladdr(address: *const c_void, found: *mut Found) -> c_int;
        fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    }

    pub fn pin() {
        const NOW: c_int = 2;
        const NODELETE: c_int = if cfg!(target_os = "macos") { 0x80 } else { 0x1000 };
        let mut found = Found { file: null(), base: null_mut(), symbol: null(), address: null_mut() };
        // SAFETY : l'adresse d'une fonction de cette bibliothèque-ci, puis le nom du fichier où elle est.
        unsafe {
            if dladdr(pin as fn() as *const c_void, &mut found) != 0 {
                dlopen(found.file, NOW | NODELETE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_read_as_on_the_command_line() {
        let mut p = Params::default();
        read_settings(" TR2=3, Sharpness=0.8;Preset=\"Very Fast\"\nEZDenoise=2 ", &mut p).unwrap();
        assert_eq!((p.tr2, p.sharpness, p.preset.as_str(), p.ez_denoise), (Some(3), Some(0.8), "Very Fast", Some(2.0)));
        assert!(read_settings("", &mut p).is_ok());
        assert!(read_settings("TR2", &mut p).unwrap_err().contains("Key=Value"));
        assert!(read_settings("NoSuchThing=1", &mut p).is_err());
    }
}
