//! OpenFX, l'interface des effets dans les logiciels de montage (<https://openfx.readthedocs.io>).
//!
//! L'hôte et le greffon se parlent par des listes de fonctions, les suites, et par des propriétés que désigne un
//! nom. Ne sont déclarées ici que les fonctions dont on se sert ; les autres gardent leur place dans la liste, car
//! c'est leur rang qui les fait trouver. Noms, rangs et nombres sont ceux des en-têtes de la norme.

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::ptr::null_mut;

/// Ce que l'hôte nous confie sans nous dire ce que c'est : un effet, un clip, un réglage, des propriétés.
pub type Handle = *mut c_void;

pub type Status = c_int;
pub const OK: Status = 0;
pub const FAILED: Status = 1;
pub const MISSING_HOST_FEATURE: Status = 4;
/// « Je n'ai rien à en dire : faites comme d'habitude. »
pub const REPLY_DEFAULT: Status = 14;

#[repr(C)]
pub struct Host {
    pub props: Handle,
    pub fetch_suite: unsafe extern "C" fn(Handle, *const c_char, c_int) -> *const c_void,
}

/// La carte de visite du greffon.
#[repr(C)]
pub struct Plugin {
    pub api: *const c_char,
    pub api_version: c_int,
    pub identifier: *const c_char,
    pub major: c_uint,
    pub minor: c_uint,
    pub set_host: unsafe extern "C" fn(*mut Host),
    pub main_entry: unsafe extern "C" fn(*const c_char, Handle, Handle, Handle) -> Status,
}

// SAFETY : des textes constants et des fonctions.
unsafe impl Sync for Plugin {}

/// Une fonction de la suite dont on ne se sert pas.
type Unused = Option<unsafe extern "C" fn()>;
type Name = *const c_char;

#[repr(C)]
pub struct PropertySuite {
    pub set_pointer: unsafe extern "C" fn(Handle, Name, c_int, *mut c_void) -> Status,
    pub set_string: unsafe extern "C" fn(Handle, Name, c_int, *const c_char) -> Status,
    pub set_double: unsafe extern "C" fn(Handle, Name, c_int, f64) -> Status,
    pub set_int: unsafe extern "C" fn(Handle, Name, c_int, c_int) -> Status,
    pub set_n: [Unused; 4],
    pub get_pointer: unsafe extern "C" fn(Handle, Name, c_int, *mut *mut c_void) -> Status,
    pub get_string: unsafe extern "C" fn(Handle, Name, c_int, *mut *mut c_char) -> Status,
    pub get_double: unsafe extern "C" fn(Handle, Name, c_int, *mut f64) -> Status,
    pub get_int: unsafe extern "C" fn(Handle, Name, c_int, *mut c_int) -> Status,
    pub get_n: [Unused; 4],
    pub reset: Unused,
    pub get_dimension: Unused,
}

#[repr(C)]
pub struct EffectSuite {
    pub get_property_set: unsafe extern "C" fn(Handle, *mut Handle) -> Status,
    pub get_param_set: unsafe extern "C" fn(Handle, *mut Handle) -> Status,
    pub clip_define: unsafe extern "C" fn(Handle, Name, *mut Handle) -> Status,
    pub clip_get_handle: unsafe extern "C" fn(Handle, Name, *mut Handle, *mut Handle) -> Status,
    pub clip_get_property_set: unsafe extern "C" fn(Handle, *mut Handle) -> Status,
    pub clip_get_image: unsafe extern "C" fn(Handle, f64, *const f64, *mut Handle) -> Status,
    pub clip_release_image: unsafe extern "C" fn(Handle) -> Status,
    pub clip_get_region_of_definition: Unused,
    pub abort: unsafe extern "C" fn(Handle) -> c_int,
    pub image_memory: [Unused; 4],
}

#[repr(C)]
pub struct ParameterSuite {
    pub define: unsafe extern "C" fn(Handle, Name, Name, *mut Handle) -> Status,
    pub get_handle: unsafe extern "C" fn(Handle, Name, *mut Handle, *mut Handle) -> Status,
    pub property_sets: [Unused; 2],
    /// Un nombre d'arguments variable, comme `scanf` : ici, toujours l'adresse où écrire la valeur.
    pub get_value: unsafe extern "C" fn(Handle, ...) -> Status,
    pub rest: [Unused; 13],
}

/// La seconde version de cette suite. Elle affiche un message qui reste, tant qu'on ne l'efface pas.
#[repr(C)]
pub struct MessageSuite {
    pub message: Unused,
    pub set_persistent: unsafe extern "C" fn(Handle, Name, Name, Name, ...) -> Status,
    pub clear_persistent: unsafe extern "C" fn(Handle) -> Status,
}

/// Des propriétés, et la suite qui les lit.
#[derive(Clone, Copy)]
pub struct Props<'a> {
    pub suite: &'a PropertySuite,
    pub set: Handle,
}

// SAFETY, pour toutes ces fonctions : `set` vient de l'hôte, qui vérifie lui-même le nom, le rang et le type ; les
// textes finissent par un zéro, et ce qu'il écrit a la taille annoncée.
impl Props<'_> {
    pub fn int(&self, name: &CStr, index: c_int) -> Option<c_int> {
        let mut value = 0;
        let status = unsafe { (self.suite.get_int)(self.set, name.as_ptr(), index, &mut value) };
        (status == OK).then_some(value)
    }

    pub fn double(&self, name: &CStr, index: c_int) -> Option<f64> {
        let mut value = 0.0;
        let status = unsafe { (self.suite.get_double)(self.set, name.as_ptr(), index, &mut value) };
        (status == OK).then_some(value)
    }

    pub fn text(&self, name: &CStr) -> Option<String> {
        let mut value = null_mut();
        let status = unsafe { (self.suite.get_string)(self.set, name.as_ptr(), 0, &mut value) };
        let known = status == OK && !value.is_null();
        known.then(|| unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned())
    }

    pub fn pointer(&self, name: &CStr) -> Option<*mut c_void> {
        let mut value = null_mut();
        let status = unsafe { (self.suite.get_pointer)(self.set, name.as_ptr(), 0, &mut value) };
        (status == OK && !value.is_null()).then_some(value)
    }

    // Un hôte refuse les propriétés qu'il ne connaît pas, et c'est son droit : aucune n'est indispensable.

    pub fn set_int(&self, name: &CStr, value: c_int) {
        unsafe { (self.suite.set_int)(self.set, name.as_ptr(), 0, value) };
    }

    pub fn set_double(&self, name: &CStr, index: c_int, value: f64) {
        unsafe { (self.suite.set_double)(self.set, name.as_ptr(), index, value) };
    }

    pub fn set_text(&self, name: &CStr, index: c_int, value: &CStr) {
        unsafe { (self.suite.set_string)(self.set, name.as_ptr(), index, value.as_ptr()) };
    }

    pub fn set_pointer(&self, name: &CStr, value: *mut c_void) {
        unsafe { (self.suite.set_pointer)(self.set, name.as_ptr(), 0, value) };
    }
}

/// Un texte pour l'hôte. Un zéro au milieu le couperait : on l'ôte.
pub fn text(s: &str) -> CString {
    CString::new(s.replace('\0', "")).expect("sans zéro")
}
