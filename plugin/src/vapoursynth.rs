//! La porte de VapourSynth : `core.qtgmc.QTGMC(clip, Preset="Slower", TFF=True)`.
//!
//! VapourSynth charge la bibliothèque et y appelle [`VapourSynthPluginInit2`], où nous annonçons une fonction. Le
//! script qui s'en sert reçoit un clip. Pour chacune de ses images, VapourSynth nous appelle deux fois : la première
//! pour savoir ce qu'il nous faut de la source, la seconde quand tout est là. Entre les deux, il garde notre [`Plan`].
//!
//! Les réglages ont les noms et le sens de ceux de havsfunc, et les images sont les siennes, à l'octet près.

mod api;

use crate::{copy_in, copy_out, guarded};
use api::{Api, Context, Core, Dependency, Map, Node, Picture, Plugin, PluginApi, VideoInfo};
use qtgmc::clip::Format;
use qtgmc::hosted::{Hosted, Plan};
use qtgmc::pixel::{Depth, Pixel};
use qtgmc::plane::Frame;
use qtgmc::qtgmc::{Kind, Params, SETTINGS};
use qtgmc::zimg::ChromaLoc;
use std::ffi::{CStr, CString, c_int, c_void};
use std::ptr::null_mut;

/// Les deux premiers nombres d'une version tiennent dans un seul.
const fn version(major: c_int, minor: c_int) -> c_int {
    major << 16 | minor
}

/// VapourSynth ouvre par ici.
///
/// # Safety
/// VapourSynth donne son propre greffon, et les fonctions pour l'inscrire.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn VapourSynthPluginInit2(plugin: *mut Plugin, api: *const PluginApi) {
    crate::stay_loaded();
    let mut numbers = qtgmc::VERSION.split('.').map(|number| number.parse().unwrap_or(0));
    let ours = version(numbers.next().unwrap_or(0), numbers.next().unwrap_or(0));
    let arguments = CString::new(arguments()).unwrap();
    // SAFETY : VapourSynth recopie tous ces textes.
    unsafe {
        let api = &*api;
        let (identifier, namespace) = (c"io.github.nico579.qtgmc".as_ptr(), c"qtgmc".as_ptr());
        let name = c"QTGMC, ported to Rust".as_ptr();
        (api.config_plugin)(identifier, namespace, name, ours, version(4, 0), 0, plugin);
        (api.register_function)(
            c"QTGMC".as_ptr(),
            arguments.as_ptr(),
            c"clip:vnode;".as_ptr(),
            create,
            null_mut(),
            plugin,
        );
    }
}

/// Un clip, puis tous les réglages, avec leur nom et leur type.
fn arguments() -> String {
    let argument = |&(name, kind): &(&str, Kind)| {
        let kind = match kind {
            Kind::Bool | Kind::Int => "int",
            Kind::Float => "float",
            Kind::Text => "data",
        };
        format!("{name}:{kind}:opt;")
    };
    std::iter::once("clip:vnode;".to_string()).chain(SETTINGS.iter().map(argument)).collect()
}

/// Un script appelle notre fonction.
unsafe extern "system" fn create(
    arguments: *const Map,
    out: *mut Map,
    _: *mut c_void,
    core: *mut Core,
    api: *const Api,
) {
    // SAFETY : VapourSynth garde sa table de fonctions tant qu'il vit, et nous n'y survivons pas.
    let api = unsafe { &*api };
    if let Err(text) = guarded(|| make(api, arguments, out, core)) {
        unsafe { (api.map_set_error)(out, message(&text).as_ptr()) };
    }
}

/// Le texte d'une erreur.
fn message(text: &str) -> CString {
    CString::new(format!("QTGMC: {}", text.trim_start_matches("QTGMC: ").replace('\0', ""))).unwrap()
}

/// Un clip de la source, à nous jusqu'à ce qu'on le rende.
struct Source {
    api: &'static Api,
    node: *mut Node,
}

// SAFETY : VapourSynth permet à tous ses fils de se servir d'un même clip.
unsafe impl Send for Source {}
unsafe impl Sync for Source {}

impl Drop for Source {
    fn drop(&mut self) {
        unsafe { (self.api.free_node)(self.node) }
    }
}

fn make(api: &'static Api, arguments: *const Map, out: *mut Map, core: *mut Core) -> Result<(), String> {
    let mut error = 0;
    // SAFETY : `clip` est obligatoire, et VapourSynth l'a vérifié.
    let source = Source { api, node: unsafe { (api.map_get_node)(arguments, c"clip".as_ptr(), 0, &mut error) } };
    let video = unsafe { *(api.get_video_info)(source.node) };
    let format = format_of(&video)?;
    let p = params(&source, arguments)?;
    if format.depth == Depth::EIGHT {
        give::<u8>(source, format, &p, out, core)
    } else {
        give::<u16>(source, format, &p, out, core)
    }
}

/// Monte la chaîne, faite pour des pixels de type `P`, et rend au script le clip qui en sort.
fn give<P: Pixel>(
    source: Source,
    format: Format,
    p: &Params,
    out: *mut Map,
    core: *mut Core,
) -> Result<(), String> {
    let api = source.api;
    let video = unsafe { *(api.get_video_info)(source.node) };
    let number = |n: i64| u64::try_from(n).unwrap_or(0);
    let fps = (number(video.fps_num), number(video.fps_den));
    // Une cadence inconnue, ou variable, s'écrit 0/0 : elle le reste.
    let hosted = Hosted::<P>::new(format, if fps.1 > 0 { fps } else { (0, 1) }, video.num_frames as usize, p)?;
    let clip = hosted.clip();
    let info = VideoInfo {
        width: clip.fmt.w as c_int,
        height: clip.fmt.h as c_int,
        fps_num: clip.fps.0 as i64,
        fps_den: if fps.1 > 0 { clip.fps.1 as i64 } else { 0 },
        num_frames: c_int::try_from(clip.len()).map_err(|_| "the clip is too long")?,
        ..video
    };
    const GENERAL: c_int = 0;
    const PARALLEL: c_int = 0;
    let dependency = Dependency { source: source.node, request_pattern: GENERAL };
    let filter = Box::into_raw(Box::new(Filter { source, hosted, format, info }));
    // SAFETY : VapourSynth recopie ce qu'il lit ici, sauf le filtre, qu'il rendra à `free`.
    unsafe {
        let name = c"QTGMC".as_ptr();
        let (get_frame, free) = (get_frame::<P>, free::<P>);
        (api.create_video_filter)(out, name, &info, get_frame, free, PARALLEL, &dependency, 1, filter.cast(), core);
    }
    Ok(())
}

fn format_of(video: &VideoInfo) -> Result<Format, String> {
    const GRAY: c_int = 1;
    const YUV: c_int = 3;
    const INTEGER: c_int = 0;
    let format = video.format;
    if video.width <= 0 || format.colour_family == 0 {
        return Err("the clip must keep one size and one format".into());
    }
    if !matches!(format.colour_family, GRAY | YUV) {
        return Err("YUV or gray only: convert the clip first, with resize".into());
    }
    let depth = Depth::new(format.bits as u32).filter(|_| format.sample_type == INTEGER);
    let depth = depth.ok_or("8 to 16 bits only, without fractions: convert the clip first")?;
    let (ssx, ssy) = (format.sub_sampling_w, format.sub_sampling_h);
    if !matches!((ssx, ssy), (0 | 1, 0) | (1, 1)) {
        return Err("4:2:0, 4:2:2 or 4:4:4 only: convert the clip first".into());
    }
    let (w, h) = (video.width as usize, video.height as usize);
    Ok(Format { w, h, ssx: ssx as u32, ssy: ssy as u32, planes: format.planes as usize, depth })
}

/// Un nombre d'une table, s'il y est.
fn int(api: &Api, map: *const Map, name: &CStr) -> Option<i64> {
    let mut error = 0;
    let value = unsafe { (api.map_get_int)(map, name.as_ptr(), 0, &mut error) };
    (error == 0).then_some(value)
}

/// La valeur d'un argument, comme on l'écrirait sur la ligne de commande ; rien, s'il n'est pas donné.
fn written(api: &Api, map: *const Map, name: &CStr, kind: Kind) -> Option<String> {
    let mut error = 0;
    // SAFETY : VapourSynth a vérifié le type, et un texte finit chez lui par un zéro.
    unsafe {
        let value = match kind {
            Kind::Bool => return int(api, map, name).map(|on| if on != 0 { "True" } else { "False" }.into()),
            Kind::Int => return int(api, map, name).map(|n| n.to_string()),
            Kind::Float => (api.map_get_float)(map, name.as_ptr(), 0, &mut error).to_string(),
            Kind::Text => {
                let text = (api.map_get_data)(map, name.as_ptr(), 0, &mut error);
                if text.is_null() { String::new() } else { CStr::from_ptr(text).to_string_lossy().into_owned() }
            }
        };
        (error == 0).then_some(value)
    }
}

/// Ce que demande le script ; et, pour l'ordre des trames et la place de la chroma, ce que dit la première image.
fn params(source: &Source, arguments: *const Map) -> Result<Params, String> {
    let api = source.api;
    let mut error = [0; 1024];
    // SAFETY : on en a le droit ici, tant que le filtre n'existe pas.
    let first = unsafe { (api.get_frame)(0, source.node, error.as_mut_ptr(), error.len() as c_int) };
    if first.is_null() {
        return Err(unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy().into_owned());
    }
    let first = Lent { api, picture: first };
    let place = first.property(c"_ChromaLocation").and_then(ChromaLoc::from_property);
    let fields = first.property(c"_FieldBased").filter(|order| matches!(order, 1 | 2));
    let mut p = Params {
        tff: fields.map(|order| order == 2),
        interlaced: fields.is_some(),
        chroma_loc: place.or(Some(ChromaLoc::Left)),
        ..Params::default()
    };
    for &(name, kind) in SETTINGS {
        if let Some(value) = written(api, arguments, &CString::new(name).unwrap(), kind) {
            p.set(name, &value)?;
        }
    }
    Ok(p)
}

/// Une image prêtée par VapourSynth, et rendue quoi qu'il arrive.
struct Lent {
    api: &'static Api,
    picture: *const Picture,
}

impl Drop for Lent {
    fn drop(&mut self) {
        unsafe { (self.api.free_frame)(self.picture) }
    }
}

impl Lent {
    fn property(&self, name: &CStr) -> Option<i64> {
        int(self.api, unsafe { (self.api.get_frame_properties_ro)(self.picture) }, name)
    }
}

/// Un clip que nous rendons.
struct Filter<P: Pixel> {
    source: Source,
    hosted: Hosted<P>,
    format: Format,
    info: VideoInfo,
}

impl<P: Pixel> Filter<P> {
    /// L'image `n` de la source, demandée d'avance.
    fn ask(&self, n: usize, context: *mut Context) -> Result<Lent, String> {
        let api = self.source.api;
        let picture = unsafe { (api.get_frame_filter)(n as c_int, self.source.node, context) };
        if picture.is_null() { Err(format!("source frame {n} is missing")) } else { Ok(Lent { api, picture }) }
    }

    /// La même, recopiée.
    fn copy(&self, n: usize, context: *mut Context) -> Result<Frame<P>, String> {
        let api = self.source.api;
        let lent = self.ask(n, context)?;
        let plane = |i: usize| {
            let ((w, h), plane) = (self.format.plane_dims(i), i as c_int);
            // SAFETY : on ne lit que ce que l'image dit contenir.
            unsafe {
                let size = [(api.get_frame_width)(lent.picture, plane), (api.get_frame_height)(lent.picture, plane)];
                if size != [w as c_int, h as c_int] {
                    return Err(format!("source frame {n} is not the size of the clip"));
                }
                Ok(copy_in((api.get_read_ptr)(lent.picture, plane), (api.get_stride)(lent.picture, plane), (w, h)))
            }
        };
        Ok(Frame { planes: (0..self.format.planes).map(plane).collect::<Result<_, _>>()? })
    }

    /// L'image que promet `plan`, dans la mémoire de VapourSynth.
    fn render(
        &self,
        n: usize,
        plan: &Plan<P>,
        context: *mut Context,
        core: *mut Core,
    ) -> Result<*const Picture, String> {
        let api = self.source.api;
        let frame = self.hosted.render(plan, |n| self.copy(n, context))?;
        let origin = self.ask(self.hosted.origin(n), context)?;
        let info = &self.info;
        // SAFETY : l'image est neuve, à la taille que nous avons annoncée, et personne d'autre ne la connaît.
        unsafe {
            let picture = (api.new_video_frame)(&info.format, info.width, info.height, origin.picture, core);
            for (i, plane) in (0..).zip(&frame.planes) {
                copy_out(plane, (api.get_write_ptr)(picture, i), (api.get_stride)(picture, i));
            }
            let map = (api.get_frame_properties_rw)(picture);
            let set = |name: &CStr, value| {
                const REPLACE: c_int = 0;
                (api.map_set_int)(map, name.as_ptr(), value, REPLACE);
            };
            set(c"_FieldBased", 0);
            let duration = [c"_DurationNum", c"_DurationDen"].map(|name| origin.property(name));
            if let [Some(num @ 1..), Some(den @ 1..)] = duration {
                let (num, den) = self.hosted.duration((num as u64, den as u64));
                set(c"_DurationNum", num as i64);
                set(c"_DurationDen", den as i64);
            }
            Ok(picture)
        }
    }
}

unsafe extern "system" fn get_frame<P: Pixel>(
    n: c_int,
    reason: c_int,
    instance: *mut c_void,
    frame_data: *mut *mut c_void,
    context: *mut Context,
    core: *mut Core,
    api: *const Api,
) -> *const Picture {
    const INITIAL: c_int = 0;
    const ALL_FRAMES_READY: c_int = 1;
    // SAFETY : le filtre est à nous, tous les fils le lisent. La case où l'on pose le plan n'appartient qu'à cette
    // image.
    unsafe {
        let (filter, n) = (&*instance.cast::<Filter<P>>(), n.max(0) as usize);
        if reason == INITIAL {
            let plan = filter.hosted.plan(n);
            for source in plan.sources.clone() {
                ((*api).request_frame_filter)(source as c_int, filter.source.node, context);
            }
            *frame_data = Box::into_raw(Box::new(plan)).cast();
            return null_mut();
        }
        // Tout est là, ou bien la source a échoué : le plan a servi dans les deux cas.
        let plan = (!(*frame_data).is_null()).then(|| Box::<Plan<P>>::from_raw((*frame_data).cast()));
        *frame_data = null_mut();
        let Some(plan) = plan.filter(|_| reason == ALL_FRAMES_READY) else { return null_mut() };
        guarded(|| filter.render(n, &plan, context, core)).unwrap_or_else(|text| {
            ((*api).set_filter_error)(message(&text).as_ptr(), context);
            null_mut()
        })
    }
}

unsafe extern "system" fn free<P: Pixel>(instance: *mut c_void, _: *mut Core, _: *const Api) {
    unsafe { drop(Box::<Filter<P>>::from_raw(instance.cast())) }
}
