//! Ce qu'on emprunte à VapourSynth (`VapourSynth4.h`) : ses structures, et sa table de fonctions.
//!
//! Il nous la tend à chaque appel. L'ordre de ses cases est celui de l'en-tête, et ne changera plus : les versions
//! suivantes n'ajoutent qu'à la fin.

use std::ffi::{c_char, c_int, c_void};

/// Ce que VapourSynth nous confie sans dire ce que c'est : on le lui rend tel quel.
#[repr(C)]
pub struct Plugin(c_void);
#[repr(C)]
pub struct Core(c_void);
#[repr(C)]
pub struct Node(c_void);
#[repr(C)]
pub struct Picture(c_void);
#[repr(C)]
pub struct Context(c_void);
#[repr(C)]
pub struct Map(c_void);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VideoFormat {
    pub colour_family: c_int,
    pub sample_type: c_int,
    pub bits: c_int,
    pub bytes: c_int,
    pub sub_sampling_w: c_int,
    pub sub_sampling_h: c_int,
    pub planes: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VideoInfo {
    pub format: VideoFormat,
    pub fps_num: i64,
    pub fps_den: i64,
    pub width: c_int,
    pub height: c_int,
    pub num_frames: c_int,
}

/// Un clip dont dépend le nôtre, et comment on le lit.
#[repr(C)]
pub struct Dependency {
    pub source: *mut Node,
    pub request_pattern: c_int,
}

/// La fonction qu'un script appelle : elle reçoit ses arguments dans une table, et rend son clip dans une autre.
pub type Create = unsafe extern "system" fn(*const Map, *mut Map, *mut c_void, *mut Core, *const Api);
pub type GetFrame = unsafe extern "system" fn(
    n: c_int,
    reason: c_int,
    instance: *mut c_void,
    frame_data: *mut *mut c_void,
    context: *mut Context,
    core: *mut Core,
    api: *const Api,
) -> *const Picture;
pub type Free = unsafe extern "system" fn(*mut c_void, *mut Core, *const Api);

/// De quoi se présenter, quand VapourSynth charge la bibliothèque.
#[repr(C)]
pub struct PluginApi {
    _get_api_version: Unused,
    pub config_plugin: unsafe extern "system" fn(
        identifier: *const c_char,
        namespace: *const c_char,
        name: *const c_char,
        version: c_int,
        api_version: c_int,
        flags: c_int,
        plugin: *mut Plugin,
    ) -> c_int,
    pub register_function: unsafe extern "system" fn(
        name: *const c_char,
        arguments: *const c_char,
        returns: *const c_char,
        create: Create,
        user_data: *mut c_void,
        plugin: *mut Plugin,
    ) -> c_int,
}

/// Une case dont on n'a pas l'usage.
type Unused = Option<unsafe extern "system" fn()>;

/// Les fonctions de VapourSynth, jusqu'à la dernière dont on se sert.
#[repr(C)]
pub struct Api {
    pub create_video_filter: unsafe extern "system" fn(
        out: *mut Map,
        name: *const c_char,
        info: *const VideoInfo,
        get_frame: GetFrame,
        free: Free,
        mode: c_int,
        dependencies: *const Dependency,
        count: c_int,
        instance: *mut c_void,
        core: *mut Core,
    ),
    _other_filters: [Unused; 6],
    pub free_node: unsafe extern "system" fn(*mut Node),
    _add_node_ref: Unused,
    _get_node_type: Unused,
    pub get_video_info: unsafe extern "system" fn(*mut Node) -> *const VideoInfo,
    _get_audio_info: Unused,
    pub new_video_frame: unsafe extern "system" fn(
        format: *const VideoFormat,
        width: c_int,
        height: c_int,
        properties: *const Picture,
        core: *mut Core,
    ) -> *mut Picture,
    _other_frames: [Unused; 3],
    pub free_frame: unsafe extern "system" fn(*const Picture),
    _add_frame_ref: Unused,
    _copy_frame: Unused,
    pub get_frame_properties_ro: unsafe extern "system" fn(*const Picture) -> *const Map,
    pub get_frame_properties_rw: unsafe extern "system" fn(*mut Picture) -> *mut Map,
    pub get_stride: unsafe extern "system" fn(*const Picture, c_int) -> isize,
    pub get_read_ptr: unsafe extern "system" fn(*const Picture, c_int) -> *const u8,
    pub get_write_ptr: unsafe extern "system" fn(*mut Picture, c_int) -> *mut u8,
    _frame_formats: [Unused; 3],
    pub get_frame_width: unsafe extern "system" fn(*const Picture, c_int) -> c_int,
    pub get_frame_height: unsafe extern "system" fn(*const Picture, c_int) -> c_int,
    _formats: [Unused; 7],
    pub get_frame: unsafe extern "system" fn(c_int, *mut Node, error: *mut c_char, c_int) -> *const Picture,
    _get_frame_async: Unused,
    pub get_frame_filter: unsafe extern "system" fn(c_int, *mut Node, *mut Context) -> *const Picture,
    pub request_frame_filter: unsafe extern "system" fn(c_int, *mut Node, *mut Context),
    _release_frame_early: Unused,
    _cache_frame: Unused,
    pub set_filter_error: unsafe extern "system" fn(*const c_char, *mut Context),
    _functions: [Unused; 4],
    _maps: [Unused; 4],
    pub map_set_error: unsafe extern "system" fn(*mut Map, *const c_char),
    _map_keys: [Unused; 7],
    pub map_get_int: unsafe extern "system" fn(*const Map, *const c_char, c_int, *mut c_int) -> i64,
    _map_other_ints: [Unused; 2],
    pub map_set_int: unsafe extern "system" fn(*mut Map, *const c_char, i64, c_int) -> c_int,
    _map_set_int_array: Unused,
    pub map_get_float: unsafe extern "system" fn(*const Map, *const c_char, c_int, *mut c_int) -> f64,
    _map_other_floats: [Unused; 4],
    pub map_get_data: unsafe extern "system" fn(*const Map, *const c_char, c_int, *mut c_int) -> *const c_char,
    _map_other_data: [Unused; 3],
    pub map_get_node: unsafe extern "system" fn(*const Map, *const c_char, c_int, *mut c_int) -> *mut Node,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    /// Le rang de chaque fonction dans `VapourSynth4.h`, compté à part.
    #[test]
    fn every_function_is_in_its_slot() {
        let slot = |offset: usize| offset / size_of::<Unused>();
        assert_eq!(slot(offset_of!(Api, free_node)), 7);
        assert_eq!(slot(offset_of!(Api, get_video_info)), 10);
        assert_eq!(slot(offset_of!(Api, new_video_frame)), 12);
        assert_eq!(slot(offset_of!(Api, free_frame)), 16);
        assert_eq!(slot(offset_of!(Api, get_frame_properties_ro)), 19);
        assert_eq!(slot(offset_of!(Api, get_stride)), 21);
        assert_eq!(slot(offset_of!(Api, get_frame_width)), 27);
        assert_eq!(slot(offset_of!(Api, get_frame)), 36);
        assert_eq!(slot(offset_of!(Api, get_frame_filter)), 38);
        assert_eq!(slot(offset_of!(Api, set_filter_error)), 42);
        assert_eq!(slot(offset_of!(Api, map_set_error)), 51);
        assert_eq!(slot(offset_of!(Api, map_get_int)), 59);
        assert_eq!(slot(offset_of!(Api, map_set_int)), 62);
        assert_eq!(slot(offset_of!(Api, map_get_float)), 64);
        assert_eq!(slot(offset_of!(Api, map_get_data)), 69);
        assert_eq!(slot(offset_of!(Api, map_get_node)), 73);
    }
}
