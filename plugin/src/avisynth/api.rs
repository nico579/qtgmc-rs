//! Ce qu'on emprunte à l'interface d'AviSynth+ pour les programmes en C (`avisynth_c.h`) : ses structures, et ses
//! fonctions.
//!
//! Un greffon en C se lie d'ordinaire à AviSynth.dll, et ne se charge plus sans elle. Le nôtre ouvre aussi chez
//! d'autres : il cherche donc ces fonctions par leur nom, une fois qu'AviSynth l'a appelé.
//!
//! En 32 bits, AviSynth+ les compile avec la convention de Windows (`stdcall`). C'est ce que Rust nomme `system`.

use std::ffi::{CStr, c_char, c_int, c_short, c_uint, c_void};
use std::sync::OnceLock;

/// Ce qu'AviSynth nous confie sans dire ce que c'est : on le lui rend tel quel.
#[repr(C)]
pub struct Env(c_void);
#[repr(C)]
pub struct Clip(c_void);
#[repr(C)]
pub struct Picture(c_void);
#[repr(C)]
pub struct Map(c_void);

/// Une valeur d'un script : la lettre de son type, et ce qu'elle contient.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Value {
    pub kind: c_short,
    pub size: c_short,
    pub content: Content,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union Content {
    pub clip: *mut c_void,
    pub boolean: c_char,
    pub integer: c_int,
    pub long: Wide<i64>,
    pub float: f32,
    pub double: Wide<f64>,
    pub text: *const c_char,
    pub array: *const Value,
}

/// Un nombre de 64 bits. Dans un AviSynth de 32 bits, il ne tient pas dans la valeur, qui n'en donne que l'adresse.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Wide<T: Copy>(#[cfg(target_pointer_width = "64")] T, #[cfg(target_pointer_width = "32")] *const T);

impl<T: Copy> Wide<T> {
    /// # Safety
    /// Ce qu'AviSynth nous a donné, et tant qu'il nous le prête.
    pub unsafe fn get(self) -> T {
        #[cfg(target_pointer_width = "64")]
        return self.0;
        #[cfg(target_pointer_width = "32")]
        unsafe {
            *self.0
        }
    }
}

/// Ce qu'on sait d'un clip avant d'en voir une image.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VideoInfo {
    pub width: c_int,
    pub height: c_int,
    pub fps_numerator: c_uint,
    pub fps_denominator: c_uint,
    pub num_frames: c_int,
    pub pixel_type: c_uint,
    pub audio_samples_per_second: c_int,
    pub sample_type: c_int,
    pub num_audio_samples: i64,
    pub channels: c_int,
    pub image_type: c_int,
}

/// Un filtre : le clip dont il part, ce qu'il annonce, et les fonctions qu'AviSynth appellera.
#[repr(C)]
pub struct Filter {
    pub child: *mut Clip,
    pub video: VideoInfo,
    pub env: *mut Env,
    pub get_frame: Option<unsafe extern "system" fn(*mut Filter, c_int) -> *mut Picture>,
    pub get_parity: Option<unsafe extern "system" fn(*mut Filter, c_int) -> c_int>,
    pub get_audio: Option<unsafe extern "system" fn(*mut Filter, *mut c_void, i64, i64) -> c_int>,
    pub set_cache_hints: Option<unsafe extern "system" fn(*mut Filter, c_int, c_int) -> c_int>,
    pub free_filter: Option<unsafe extern "system" fn(*mut Filter)>,
    pub error: *const c_char,
    pub user_data: *mut c_void,
}

/// La fonction qu'AviSynth appelle quand un script prononce le nom de la nôtre.
pub type Create = unsafe extern "system" fn(*mut Env, Value, *mut c_void) -> Value;

macro_rules! functions {
    ($($name:ident($($argument:ty),*) $(-> $result:ty)?;)*) => {
        /// Les fonctions d'AviSynth dont on se sert, sous leur nom, moins `avs_`.
        pub struct Api {
            $(pub $name: unsafe extern "system" fn($($argument),*) $(-> $result)?,)*
        }

        impl Api {
            /// Celles que donne `find`. Il les faut toutes.
            fn load(find: impl Fn(&CStr) -> *const c_void) -> Option<Api> {
                $(
                    let name = CStr::from_bytes_with_nul(concat!("avs_", stringify!($name), "\0").as_bytes()).unwrap();
                    let $name = find(name);
                    if $name.is_null() {
                        return None;
                    }
                )*
                // SAFETY : chacune est ici telle que la déclare `avisynth_c.h`.
                unsafe {
                    Some(Api { $($name: {
                        type Function = unsafe extern "system" fn($($argument),*) $(-> $result)?;
                        std::mem::transmute::<*const c_void, Function>($name)
                    },)* })
                }
            }
        }
    };
}

functions! {
    add_function(*mut Env, *const c_char, *const c_char, Create, *mut c_void) -> c_int;
    check_version(*mut Env, c_int) -> c_int;
    save_string(*mut Env, *const c_char, c_int) -> *mut c_char;
    new_c_filter(*mut Env, *mut *mut Filter, Value, c_int) -> *mut Clip;
    set_to_clip(*mut Value, *mut Clip);
    release_clip(*mut Clip);
    clip_get_error(*mut Clip) -> *const c_char;
    get_parity(*mut Clip, c_int) -> c_int;
    set_cache_hints(*mut Clip, c_int, c_int) -> c_int;
    get_frame(*mut Clip, c_int) -> *mut Picture;
    new_video_frame_a(*mut Env, *const VideoInfo, c_int) -> *mut Picture;
    release_video_frame(*mut Picture);
    get_pitch_p(*const Picture, c_int) -> c_int;
    get_row_size_p(*const Picture, c_int) -> c_int;
    get_height_p(*const Picture, c_int) -> c_int;
    get_read_ptr_p(*const Picture, c_int) -> *const u8;
    get_write_ptr_p(*const Picture, c_int) -> *mut u8;
    copy_frame_props(*mut Env, *const Picture, *mut Picture);
    get_frame_props_ro(*mut Env, *const Picture) -> *const Map;
    get_frame_props_rw(*mut Env, *mut Picture) -> *mut Map;
    prop_get_int(*mut Env, *const Map, *const c_char, c_int, *mut c_int) -> i64;
    prop_set_int(*mut Env, *mut Map, *const c_char, i64, c_int) -> c_int;
}

/// Les fonctions de l'AviSynth qui nous a chargés, s'il les a toutes.
pub fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| Api::load(find)).as_ref()
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleA(name: *const c_char) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *const c_void;
}

fn find(name: &CStr) -> *const c_void {
    // SAFETY : AviSynth nous a chargés, il est donc là ; sinon, la poignée est nulle, et Windows ne trouve rien.
    unsafe { GetProcAddress(GetModuleHandleA(c"AviSynth".as_ptr()), name.as_ptr()) }
}
