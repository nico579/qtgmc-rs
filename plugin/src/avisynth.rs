//! La porte d'AviSynth+ : `QTGMC_rs(Preset="Slower")`, dans un script.
//!
//! AviSynth charge la bibliothèque, y appelle [`avisynth_c_plugin_init`], puis nous demande un filtre chaque fois qu'un
//! script prononce notre nom. Un filtre, pour lui, est un clip comme un autre : il en veut une image, puis la suivante,
//! et de plusieurs fils à la fois si le script finit par `Prefetch`.
//!
//! Ce nom n'est pas `QTGMC` : c'est celui du script de -Vit-, que beaucoup ont déjà, et il ne faut pas qu'on prenne
//! l'un pour l'autre. Les réglages, eux, portent les noms de havsfunc, qui sont presque toujours les siens.

mod api;

use crate::{copy_in, copy_out, guarded};
use api::{Api, Clip, Content, Env, Filter, Map, Picture, Value, VideoInfo, api};
use qtgmc::clip::Format;
use qtgmc::hosted::{self, Hosted};
use qtgmc::pixel::{Depth, Pixel};
use qtgmc::plane::Frame;
use qtgmc::qtgmc::{Kind, Params, SETTINGS};
use qtgmc::zimg::ChromaLoc;
use std::ffi::{CStr, CString, c_char, c_int, c_short, c_uint, c_void};
use std::ptr::null_mut;

const NAME: &CStr = c"QTGMC_rs";

/// Les noms des plans, dans l'ordre où nous les rangeons.
const PLANES: [c_int; 3] = [1, 2, 4];

/// Les mots qu'échangent un filtre et le cache d'AviSynth.
const SET_MIN_CAPACITY: c_int = 502;
const GET_MT_MODE: c_int = 509;
/// De combien d'images les fils de `Prefetch` se devancent, à peu près.
const MARGIN: usize = 16;

/// AviSynth+ ouvre par ici un greffon qui n'est pas écrit en C++.
///
/// # Safety
/// AviSynth donne son propre environnement.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn avisynth_c_plugin_init(env: *mut Env) -> *const c_char {
    crate::stay_loaded();
    let Some(api) = api() else { return c"QTGMC needs AviSynth+ 3.7.1 or later".as_ptr() };
    let arguments = CString::new(arguments()).unwrap();
    // SAFETY : AviSynth recopie ce qu'on lui donne, sauf l'adresse des fonctions, qui restent là jusqu'à la fin.
    unsafe {
        let functions = (&raw const *api).cast_mut().cast();
        (api.add_function)(env, NAME.as_ptr(), arguments.as_ptr(), create, functions);
    }
    c"QTGMC, ported to Rust: https://github.com/nico579/qtgmc-rs".as_ptr()
}

/// Et depuis la version 3.7.4, par là, s'il sait lire les nombres de 64 bits.
///
/// # Safety
/// Comme [`avisynth_c_plugin_init`].
#[unsafe(no_mangle)]
pub unsafe extern "system" fn avisynth_c_plugin_init2(env: *mut Env) -> *const c_char {
    unsafe { avisynth_c_plugin_init(env) }
}

/// Un clip, puis tous les réglages, avec leur nom et leur type.
fn arguments() -> String {
    let argument = |&(name, kind): &(&str, Kind)| {
        let kind = match kind {
            // Un contraste, ou `true`.
            _ if name == "ShowNoise" => '.',
            Kind::Bool => 'b',
            Kind::Int => 'i',
            Kind::Float => 'f',
            Kind::Text => 's',
        };
        format!("[{name}]{kind}")
    };
    std::iter::once("c".to_string()).chain(SETTINGS.iter().map(argument)).collect()
}

/// La valeur d'un argument, comme on l'écrirait sur la ligne de commande ; rien, s'il n'est pas donné.
fn written(value: &Value) -> Option<String> {
    // SAFETY : la lettre dit ce que contient la valeur.
    unsafe {
        Some(match value.kind as u8 {
            b'b' => if value.content.boolean != 0 { "True" } else { "False" }.to_string(),
            b'i' => value.content.integer.to_string(),
            b'l' => value.content.long.get().to_string(),
            b'f' => value.content.float.to_string(),
            b'd' => value.content.double.get().to_string(),
            b's' => CStr::from_ptr(value.content.text).to_string_lossy().into_owned(),
            _ => return None,
        })
    }
}

/// Un script demande notre filtre.
unsafe extern "system" fn create(env: *mut Env, args: Value, functions: *mut c_void) -> Value {
    // SAFETY : ce que nous avons donné en nous inscrivant, puis la liste qu'AviSynth a vérifiée.
    let (api, args) = unsafe {
        (&*functions.cast::<Api>(), std::slice::from_raw_parts(args.content.array, args.size as usize))
    };
    guarded(|| make(api, env, args)).unwrap_or_else(|text| {
        let content = Content { text: message(api, env, &text) };
        Value { kind: b'e' as c_short, size: 0, content }
    })
}

/// Le texte d'une erreur, qu'AviSynth garde jusqu'à la fin du script.
fn message(api: &Api, env: *mut Env, text: &str) -> *const c_char {
    let text = format!("{}: {}", NAME.to_string_lossy(), text.trim_start_matches("QTGMC: ").replace('\0', ""));
    unsafe { (api.save_string)(env, text.as_ptr().cast(), text.len() as c_int) }
}

/// Un clip tenu en main, et rendu quoi qu'il arrive.
struct Held {
    api: &'static Api,
    clip: *mut Clip,
}

impl Drop for Held {
    fn drop(&mut self) {
        unsafe { (self.api.release_clip)(self.clip) }
    }
}

fn make(api: &'static Api, env: *mut Env, args: &[Value]) -> Result<Value, String> {
    // Plus tôt, lire une propriété faisait tomber AviSynth.
    if unsafe { (api.check_version)(env, 9) } != 0 {
        return Err("AviSynth+ 3.7.1 or later is needed".into());
    }
    let mut filter = null_mut();
    // SAFETY : le premier argument est un clip. Le filtre vit autant que ce qu'on nous rend, et personne d'autre ne le
    // connaît encore.
    let (held, filter) = unsafe {
        let clip = (api.new_c_filter)(env, &mut filter, args[0], 1);
        (Held { api, clip }, &mut *filter)
    };
    let video = filter.video;
    let format = format_of(&video)?;
    let p = params(api, filter, &args[1..])?;
    if format.depth == Depth::EIGHT {
        attach::<u8>(api, filter, format, &p)?;
    } else {
        attach::<u16>(api, filter, format, &p)?;
    }
    // On lit la source en avance, puis on y revient, le moment venu, pour les propriétés de l'image. Qu'AviSynth la
    // garde jusque-là : un décodeur recule mal.
    let (before, after) = hosted::reach(format, &p)?;
    unsafe { (api.set_cache_hints)(filter.child, SET_MIN_CAPACITY, (before + after + 1 + MARGIN) as c_int) };
    let mut value = Value { kind: b'v' as c_short, size: 0, content: Content { clip: null_mut() } };
    unsafe { (api.set_to_clip)(&mut value, held.clip) };
    Ok(value)
}

/// Attache au filtre la chaîne, faite pour des pixels de type `P`, et les fonctions qu'AviSynth appellera.
fn attach<P: Pixel>(api: &'static Api, filter: &mut Filter, format: Format, p: &Params) -> Result<(), String> {
    let video = filter.video;
    let fps = (video.fps_numerator.into(), video.fps_denominator.into());
    let hosted = Hosted::<P>::new(format, fps, video.num_frames as usize, p)?;
    let out = hosted.clip();
    let number = |n: u64| c_uint::try_from(n).map_err(|_| "the frame rate is out of range");
    filter.video = VideoInfo {
        width: out.fmt.w as c_int,
        height: out.fmt.h as c_int,
        fps_numerator: number(out.fps.0)?,
        fps_denominator: number(out.fps.1)?,
        num_frames: c_int::try_from(out.len()).map_err(|_| "the clip is too long")?,
        ..video
    };
    filter.get_frame = Some(get_frame::<P>);
    filter.get_parity = Some(get_parity::<P>);
    filter.set_cache_hints = Some(set_cache_hints);
    filter.free_filter = Some(free_filter::<P>);
    filter.user_data = Box::into_raw(Box::new(Chain { api, hosted, format })).cast();
    Ok(())
}

/// La forme des images. AviSynth l'écrit bit par bit.
fn format_of(video: &VideoInfo) -> Result<Format, String> {
    const YUV: c_uint = 1 << 31 | 1 << 29;
    const ONLY_LUMA: c_uint = 1 << 30;
    const RGB_OR_ALPHA: c_uint = 1 << 28 | 1 << 27;
    const FIELDS: c_int = 1 << 2;
    let bits = video.pixel_type;
    if video.width <= 0 {
        return Err("there is no video in this clip".into());
    }
    if video.image_type & FIELDS != 0 {
        return Err("the clip holds separate fields: join them first, with Weave()".into());
    }
    if bits & YUV != YUV || bits & RGB_OR_ALPHA != 0 {
        return Err("4:2:0, 4:2:2, 4:4:4 or gray only: convert first, with ConvertToYUV422(interlaced=true)".into());
    }
    let depth = match bits >> 16 & 7 {
        0 => 8,
        1 => 16,
        5 => 10,
        6 => 12,
        7 => 14,
        _ => 0,
    };
    let depth = Depth::new(depth).ok_or("8 to 16 bits only, without fractions: convert first, with ConvertBits(16)")?;
    let (w, h) = (video.width as usize, video.height as usize);
    let shape = |ssx, ssy, planes| Ok(Format { w, h, ssx, ssy, planes, depth });
    match (bits & 7, bits >> 8 & 7) {
        _ if bits & ONLY_LUMA != 0 => shape(0, 0, 1),
        (0, 0) => shape(1, 1, 3),
        (0, 3) => shape(1, 0, 3),
        (3, 3) => shape(0, 0, 3),
        _ => Err("this chroma is not supported: convert first, with ConvertToYUV422(interlaced=true)".into()),
    }
}

/// Ce que demande le script ; et, pour l'ordre des trames et la place de la chroma, ce que dit le clip.
fn params(api: &'static Api, filter: &Filter, args: &[Value]) -> Result<Params, String> {
    let tff = unsafe { (api.get_parity)(filter.child, 0) } != 0;
    // Une première image illisible le restera : on le dira quand il faudra la rendre.
    let first = Lent::ask(api, filter.child, 0).ok();
    let place = first.and_then(|first| ChromaLoc::from_property(first.property(filter.env, c"_ChromaLocation")?));
    let place = place.or(Some(ChromaLoc::Left));
    let mut p = Params { tff: Some(tff), interlaced: true, chroma_loc: place, ..Params::default() };
    for ((name, _), value) in SETTINGS.iter().zip(args) {
        if let Some(value) = written(value) {
            p.set(name, &value)?;
        }
    }
    Ok(p)
}

/// Une image prêtée par AviSynth, et rendue quoi qu'il arrive.
struct Lent {
    api: &'static Api,
    picture: *mut Picture,
}

impl Drop for Lent {
    fn drop(&mut self) {
        unsafe { (self.api.release_video_frame)(self.picture) }
    }
}

impl Lent {
    fn ask(api: &'static Api, clip: *mut Clip, n: usize) -> Result<Lent, String> {
        // SAFETY : un clip vivant, demandé dans le fil où AviSynth nous appelle.
        unsafe {
            let picture = (api.get_frame)(clip, n as c_int);
            if !picture.is_null() {
                return Ok(Lent { api, picture });
            }
            let error = (api.clip_get_error)(clip);
            let error = (!error.is_null()).then(|| CStr::from_ptr(error).to_string_lossy());
            Err(format!("source frame {n}: {}", error.as_deref().unwrap_or("not given")))
        }
    }

    fn property(&self, env: *mut Env, name: &CStr) -> Option<i64> {
        let mut error = 0;
        // SAFETY : l'image est encore à nous.
        unsafe {
            let map = (self.api.get_frame_props_ro)(env, self.picture);
            let value = (self.api.prop_get_int)(env, map, name.as_ptr(), 0, &mut error);
            (error == 0).then_some(value)
        }
    }
}

/// La chaîne d'un filtre.
struct Chain<P: Pixel> {
    api: &'static Api,
    hosted: Hosted<P>,
    format: Format,
}

impl<P: Pixel> Chain<P> {
    /// L'image `n` de la source, recopiée.
    fn source(&self, child: *mut Clip, n: usize) -> Result<Frame<P>, String> {
        let api = self.api;
        let lent = Lent::ask(api, child, n)?;
        let plane = |i: usize| {
            let ((w, h), name) = (self.format.plane_dims(i), PLANES[i]);
            // SAFETY : on ne lit que ce que l'image dit contenir.
            unsafe {
                let size = ((api.get_row_size_p)(lent.picture, name), (api.get_height_p)(lent.picture, name));
                if size != ((w * size_of::<P>()) as c_int, h as c_int) {
                    return Err(format!("source frame {n} is not the size of the clip"));
                }
                let (from, pitch) = ((api.get_read_ptr_p)(lent.picture, name), (api.get_pitch_p)(lent.picture, name));
                Ok(copy_in(from, pitch as isize, (w, h)))
            }
        };
        Ok(Frame { planes: (0..self.format.planes).map(plane).collect::<Result<_, _>>()? })
    }

    /// L'image `n` du filtre, dans la mémoire d'AviSynth.
    fn render(&self, child: *mut Clip, env: *mut Env, video: *const VideoInfo, n: usize) -> Result<Lent, String> {
        let api = self.api;
        let frame = self.hosted.render(&self.hosted.plan(n), |n| self.source(child, n))?;
        let origin = Lent::ask(api, child, self.hosted.origin(n))?;
        // SAFETY : l'image est neuve, à la taille que nous avons annoncée, et personne d'autre ne la connaît.
        unsafe {
            let picture = (api.new_video_frame_a)(env, video, 64);
            if picture.is_null() {
                return Err("out of memory".into());
            }
            let out = Lent { api, picture };
            for (plane, name) in frame.planes.iter().zip(PLANES) {
                copy_out(plane, (api.get_write_ptr_p)(picture, name), (api.get_pitch_p)(picture, name) as isize);
            }
            (api.copy_frame_props)(env, origin.picture, picture);
            let map = (api.get_frame_props_rw)(env, picture);
            self.set(env, map, c"_FieldBased", 0);
            let duration = [c"_DurationNum", c"_DurationDen"].map(|name| origin.property(env, name));
            if let [Some(num @ 1..), Some(den @ 1..)] = duration {
                let (num, den) = self.hosted.duration((num as u64, den as u64));
                self.set(env, map, c"_DurationNum", num as i64);
                self.set(env, map, c"_DurationDen", den as i64);
            }
            Ok(out)
        }
    }

    unsafe fn set(&self, env: *mut Env, map: *mut Map, name: &CStr, value: i64) {
        const REPLACE: c_int = 0;
        unsafe { (self.api.prop_set_int)(env, map, name.as_ptr(), value, REPLACE) };
    }
}

/// La chaîne que nous avons attachée au filtre.
///
/// # Safety
/// Le filtre est un des nôtres, et ses pixels sont de type `P`. Plusieurs fils passent ici à la fois : on n'en prend
/// pas de référence.
unsafe fn chain<'a, P: Pixel>(filter: *mut Filter) -> &'a Chain<P> {
    unsafe { &*(*filter).user_data.cast() }
}

unsafe extern "system" fn get_frame<P: Pixel>(filter: *mut Filter, n: c_int) -> *mut Picture {
    // SAFETY : AviSynth nous appelle avec notre filtre, et une image dont il a borné le rang.
    unsafe {
        let chain = chain::<P>(filter);
        let (child, env, video) = ((*filter).child, (*filter).env, &raw const (*filter).video);
        match guarded(|| chain.render(child, env, video, n.max(0) as usize)) {
            // L'image est à lui, maintenant : il la rendra.
            Ok(out) => std::mem::ManuallyDrop::new(out).picture,
            Err(text) => {
                (*filter).error = message(chain.api, env, &text);
                null_mut()
            }
        }
    }
}

/// L'ordre des trames de la source, comme chez -Vit- : qui réentrelace ensuite s'y retrouve.
unsafe extern "system" fn get_parity<P: Pixel>(filter: *mut Filter, n: c_int) -> c_int {
    unsafe {
        let chain = chain::<P>(filter);
        (chain.api.get_parity)((*filter).child, chain.hosted.origin(n.max(0) as usize) as c_int)
    }
}

/// Un seul filtre suffit à tous les fils : il a déjà les siens.
unsafe extern "system" fn set_cache_hints(_: *mut Filter, hint: c_int, _: c_int) -> c_int {
    const NICE_FILTER: c_int = 1;
    if hint == GET_MT_MODE { NICE_FILTER } else { 0 }
}

unsafe extern "system" fn free_filter<P: Pixel>(filter: *mut Filter) {
    unsafe { drop(Box::<Chain<P>>::from_raw((*filter).user_data.cast())) }
}
