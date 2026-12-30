//! Ce qu'on emprunte à l'interface des filtres de VirtualDub (`vdvideofilt.h`) : ses structures, et ses fonctions.
//!
//! Elle est écrite en C++. Mais une référence n'y est qu'une adresse, et un objet commence par l'adresse d'une table,
//! où ses fonctions se suivent dans l'ordre où sa classe les déclare. On peut donc l'écrire aussi en Rust.
//!
//! En 32 bits, elle emploie trois conventions d'appel. Le filtre et les fonctions de VirtualDub suivent celle du C ;
//! les objets, celle de Windows (`system`) quand leur classe la nomme, et sinon la leur ([`method!`]). En 64 bits, il
//! n'y en a plus qu'une.
//!
//! Deux fonctions du filtre, `start` et `run`, peuvent finir par une exception de C++ : c'est ainsi que VirtualDub veut
//! apprendre une erreur. D'où leur `C-unwind`, qui la laisse passer.

use std::ffi::{c_char, c_int, c_long, c_void};

/// Une fonction d'un objet de C++ dont la classe ne nomme pas la convention : son type, ou elle-même. En 32 bits,
/// l'adresse de l'objet passe par un registre, et le reste par la pile (`thiscall`).
#[cfg(target_arch = "x86")]
macro_rules! method {
    (fn($($argument:ty),*) $(-> $result:ty)?) => { unsafe extern "thiscall" fn($($argument),*) $(-> $result)? };
    ($(fn $name:ident($($argument:ident: $kind:ty),*) $(-> $result:ty)? $body:block)*) => {
        $(unsafe extern "thiscall" fn $name($($argument: $kind),*) $(-> $result)? $body)*
    };
}
#[cfg(not(target_arch = "x86"))]
macro_rules! method {
    (fn($($argument:ty),*) $(-> $result:ty)?) => { unsafe extern "C" fn($($argument),*) $(-> $result)? };
    ($(fn $name:ident($($argument:ident: $kind:ty),*) $(-> $result:ty)? $body:block)*) => {
        $(unsafe extern "C" fn $name($($argument: $kind),*) $(-> $result)? $body)*
    };
}
#[cfg(test)]
pub(super) use method;

/// Une fenêtre de Windows.
pub type Window = *mut c_void;

/// La version de l'interface qu'on suit, celle de VirtualDub2, et la plus ancienne dont on se contente, celle de
/// VirtualDub 1.9.11 : un filtre y demande déjà plusieurs images à la fois, et peut laisser l'hôte ranger les siennes.
pub const VERSION: c_int = 20;
pub const OLDEST: c_int = 15;
/// De même pour ce que VirtualDub2 y ajoute. Depuis la 2, il dit combien de bits comptent dans un pixel.
pub const MODERN_VERSION: c_int = 6;
pub const MODERN_OLDEST: c_int = 2;

/// Un filtre, tel qu'il se décrit : ses noms, et les fonctions que VirtualDub appellera.
#[repr(C)]
pub struct Definition {
    /// Réservé à VirtualDub.
    pub links: [*const c_void; 3],
    pub name: *const c_char,
    pub description: *const c_char,
    pub maker: *const c_char,
    pub private: *const c_void,
    /// Combien d'octets VirtualDub nous garde pour chaque filtre posé.
    pub instance_size: c_int,
    pub init: Option<unsafe extern "C" fn(*mut Activation, *const Functions) -> c_int>,
    pub deinit: Option<unsafe extern "C" fn(*mut Activation, *const Functions)>,
    pub run: Option<unsafe extern "C-unwind" fn(*const Activation, *const Functions) -> c_int>,
    pub param: Option<unsafe extern "C" fn(*mut Activation, *const Functions) -> c_long>,
    pub configure: Option<unsafe extern "C" fn(*mut Activation, *const Functions, Window) -> c_int>,
    pub old_text: *const c_void,
    pub start: Option<unsafe extern "C-unwind" fn(*mut Activation, *const Functions) -> c_int>,
    pub end: Option<unsafe extern "C" fn(*mut Activation, *const Functions) -> c_int>,
    pub script: *const ScriptObject,
    pub script_text: Option<unsafe extern "C" fn(*mut Activation, *const Functions, *mut c_char, c_int) -> bool>,
    pub text: Option<unsafe extern "C" fn(*const Activation, *const Functions, *mut c_char, c_int)>,
    pub serialize: *const c_void,
    pub deserialize: *const c_void,
    pub old_copy: *const c_void,
    pub old_prefetch: *const c_void,
    pub copy: Option<
        unsafe extern "C" fn(*mut Activation, *const Functions, *mut c_void, *mut Activation, *const Functions),
    >,
    pub prefetch: Option<unsafe extern "C" fn(*const Activation, *const Functions, i64, *mut Prefetcher) -> bool>,
    pub event: Option<unsafe extern "C" fn(*const Activation, *const Functions, u32, *const c_void) -> bool>,
    pub run_on_card: *const c_void,
    /// Combien de vidéos il mêle au moins, et au plus ; moins une.
    pub sources: [i32; 2],
    pub about: *const c_void,
    pub configure_all: *const c_void,
    pub modern: *const ModernDefinition,
}

/// Ce qu'un filtre peut dire de plus à VirtualDub2. Nous n'avons rien à dire, mais il faut le lui donner pour qu'il
/// nous propose des images de plus de 8 bits.
#[repr(C)]
pub struct ModernDefinition {
    pub activate: *const c_void,
    pub param: *const c_void,
}

// SAFETY : ces descriptions ne changent jamais.
unsafe impl Sync for Definition {}
unsafe impl Sync for ModernDefinition {}

/// Les fonctions de VirtualDub.
#[repr(C)]
pub struct Functions {
    pub add_filter: unsafe extern "C" fn(*mut c_void, *const Definition, c_int) -> *mut c_void,
    pub others: [*const c_void; 5],
    /// Lance l'exception qui porte ce texte. On n'en revient pas.
    pub except: unsafe extern "C-unwind" fn(*const c_char, ...),
}

/// Celle que VirtualDub2 donne à la place.
#[repr(C)]
pub struct ModernFunctions {
    pub add_filter:
        unsafe extern "C" fn(*mut c_void, *const Definition, c_int, *const ModernDefinition, c_int) -> *mut c_void,
}

/// Un filtre posé sur une vidéo, et l'image du moment.
#[repr(C)]
pub struct Activation {
    pub definition: *const Definition,
    /// Les octets qu'il nous garde.
    pub data: *mut c_void,
    pub dst: *mut Bitmap,
    pub src: *mut Bitmap,
    pub old: [*mut c_void; 2],
    pub rectangle: [u32; 4],
    pub state: *mut c_void,
    pub old_preview: *mut c_void,
    /// L'aperçu, pendant qu'on règle le filtre.
    pub preview: *mut Preview,
    /// Les images demandées, dans l'ordre où on les a demandées.
    pub source_count: u32,
    pub sources: *const *const Bitmap,
    pub outputs: *const *const Bitmap,
    pub card: *mut c_void,
    pub stream_count: u32,
    pub streams: *const *const Bitmap,
    /// Ce qu'ajoute VirtualDub2. L'autre s'arrête avant : on ne le lit que pour un format qu'il ne connaît pas.
    pub modern: *const ModernActivation,
}

#[repr(C)]
pub struct ModernActivation {
    pub definition: *const Definition,
    pub modern_definition: *const ModernDefinition,
    pub data: *mut c_void,
    pub others: [*mut c_void; 3],
    pub reader: *mut PixmapReader,
}

/// Une image, ou la forme qu'elle aura. Des deux façons de la décrire, on n'emploie que la plus récente (`layout`, et
/// `pixmap` quand elle est là).
#[repr(C)]
pub struct Bitmap {
    pub table: *const c_void,
    pub data: *mut c_void,
    pub palette: *const c_void,
    pub depth: i32,
    pub w: i32,
    pub h: i32,
    pub pitch: isize,
    pub modulo: isize,
    pub size: isize,
    pub offset: isize,
    pub flags: u32,
    pub device: *mut c_void,
    /// Combien d'images par seconde : une fraction.
    pub rate: [u32; 2],
    /// Combien d'images en tout ; −1 si l'on n'en sait rien.
    pub count: i64,
    pub layout: *mut Layout,
    pub pixmap: *const Pixmap,
    pub aspect: [u32; 2],
    /// Le rang de l'image.
    pub number: i64,
    pub start: i64,
    pub end: i64,
    pub cookie: i64,
    pub card: u32,
    pub border: [u32; 2],
}

/// Une image : ses trois plans, et la distance d'une ligne à la suivante dans chacun.
#[repr(C)]
pub struct Pixmap {
    pub data: *mut u8,
    pub palette: *const c_void,
    pub w: i32,
    pub h: i32,
    pub pitch: isize,
    pub format: i32,
    pub data2: *mut u8,
    pub pitch2: isize,
    pub data3: *mut u8,
    pub pitch3: isize,
}

/// La forme d'une image qu'on n'a pas encore : la même chose, avec des distances au lieu d'adresses.
#[repr(C)]
pub struct Layout {
    pub data: isize,
    pub palette: *const c_void,
    pub w: i32,
    pub h: i32,
    pub pitch: isize,
    pub format: i32,
    pub data2: isize,
    pub pitch2: isize,
    pub data3: isize,
    pub pitch3: isize,
}

/// Ce que VirtualDub2 sait d'une image, et que son format ne dit pas.
#[repr(C)]
pub struct PixmapInfo {
    /// Le blanc, dans chacun des plans : 1023 pour 10 bits.
    pub white: [u32; 4],
}

/// Un objet de C++, dont on n'appelle que les fonctions de la table `T`.
#[repr(C)]
pub struct Object<T> {
    pub table: *const T,
}

pub type PixmapReader = Object<PixmapReaderTable>;
pub type Prefetcher = Object<PrefetcherTable>;
pub type Preview = Object<PreviewTable>;

#[repr(C)]
pub struct PixmapReaderTable {
    pub info: method!(fn(*mut PixmapReader, *const Pixmap) -> *const PixmapInfo),
}

#[repr(C)]
pub struct PrefetcherTable {
    pub others: [*const c_void; 3],
    /// Demande une image de la source : le rang de la source, celui de l'image, et un nombre qu'on retrouvera avec elle.
    pub frame: unsafe extern "system" fn(*mut Prefetcher, i32, i64, u64),
    pub direct: *const c_void,
    /// Dit de quelle image vient celle qu'on rendra. C'est elle que montre la barre de temps.
    pub origin: unsafe extern "system" fn(*mut Prefetcher, i32, i64),
}

#[repr(C)]
pub struct PreviewTable {
    pub callbacks: [*const c_void; 2],
    pub is_enabled: method!(fn(*mut Preview) -> bool),
    pub toggle: method!(fn(*mut Preview, Window)),
    pub others: [*const c_void; 2],
    /// Reprend tout depuis le début : le format a pu changer.
    pub redo: method!(fn(*mut Preview)),
    pub undo: *const c_void,
    /// Confie à l'aperçu le bouton qui l'ouvre.
    pub init_button: method!(fn(*mut Preview, Window)),
}

/// Les fonctions qu'un script peut appeler sur le filtre. La liste finit par une ligne vide.
#[repr(C)]
pub struct ScriptObject {
    pub lookup: *const c_void,
    pub functions: *const ScriptFunction,
    pub objects: *const c_void,
}

#[repr(C)]
pub struct ScriptFunction {
    pub call: Option<unsafe extern "C" fn(*mut c_void, *mut Activation, *const ScriptValue, c_int)>,
    pub name: *const c_char,
    /// La lettre de ce qu'elle rend (`0` : rien), puis celles de ses arguments (`s` : un texte).
    pub arguments: *const c_char,
}

/// Une valeur d'un script. Nous ne lisons que des textes, dont VirtualDub a vérifié que c'en était.
#[repr(C)]
pub struct ScriptValue {
    pub kind: c_int,
    pub object: *const c_void,
    pub text: *const *const c_char,
}

// SAFETY : ces listes ne changent jamais.
unsafe impl Sync for ScriptObject {}
unsafe impl Sync for ScriptFunction {}
