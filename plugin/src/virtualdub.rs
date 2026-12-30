//! La porte de VirtualDub : un filtre de plus dans sa liste, *QTGMC*.
//!
//! VirtualDub charge les greffons de son dossier `plugins64`, ou `plugins32` s'il est de 32 bits. VirtualDub2 appelle
//! [`FilterModModuleInit`], l'original [`VirtualdubFilterModuleInit2`], et l'un comme l'autre retient le filtre que
//! nous lui décrivons. Posé sur une vidéo, ce filtre reçoit ensuite trois sortes de questions :
//!
//! - `param` : sais-tu lire ce format d'image ? VirtualDub en propose plusieurs, jusqu'à ce qu'un convienne, et
//!   convertit la vidéo s'il le faut. Nous disons en retour la taille, la cadence et la longueur de ce qui sortira ;
//! - `prefetch` : pour rendre telle image, lesquelles de la source te faut-il ?
//! - `run` : les voici. Rends la tienne.
//!
//! Il ne demande qu'une image à la fois, et un seul cœur y suffirait. Pour occuper les autres, nous prenons de
//! l'avance ([`qtgmc::hosted`]), et demandons donc aussi les images qu'il faudra aux suivantes.
//!
//! Le dialogue des réglages est dans [`panel`].

mod api;
mod panel;
#[cfg(test)]
mod tests;

use crate::{PRESETS, copy_in, copy_out, guarded, read_settings, words};
use api::*;
use qtgmc::clip::Format;
use qtgmc::hosted::Hosted;
use qtgmc::pixel::{Depth, Pixel};
use qtgmc::plane::Frame;
use qtgmc::qtgmc::Params;
use qtgmc::zimg::ChromaLoc;
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_void};
use std::ops::Range;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// VirtualDub ne donne pas plus d'images que cela à la fois.
const MOST: usize = 32;

static DEFINITION: Definition = Definition {
    links: [null(); 3],
    name: c"QTGMC".as_ptr(),
    description: c"Motion-compensated deinterlacer: one full image per field. Put it first in the list, before any \
                   filter that moves or resizes the picture."
        .as_ptr(),
    maker: c"https://github.com/nico579/qtgmc-rs".as_ptr(),
    private: null(),
    instance_size: size_of::<*const Instance>() as c_int,
    init: Some(init),
    deinit: Some(deinit),
    run: Some(run),
    param: Some(param),
    configure: Some(configure),
    old_text: null(),
    start: Some(start),
    end: Some(end),
    script: &SCRIPT,
    script_text: Some(script_text),
    text: Some(text),
    serialize: null(),
    deserialize: null(),
    old_copy: null(),
    old_prefetch: null(),
    copy: Some(copy),
    prefetch: Some(prefetch),
    event: Some(event),
    run_on_card: null(),
    sources: [0; 2],
    about: null(),
    configure_all: null(),
    modern: &MODERN,
};
static MODERN: ModernDefinition = ModernDefinition { activate: null(), param: null() };

/// Ce que VirtualDub écrit dans ses scripts pour retrouver nos réglages : `Config("Preset=Slower TFF=True")`.
static SCRIPT: ScriptObject = ScriptObject { lookup: null(), functions: SCRIPT_FUNCTIONS.as_ptr(), objects: null() };
static SCRIPT_FUNCTIONS: [ScriptFunction; 2] = [
    ScriptFunction { call: Some(config), name: c"Config".as_ptr(), arguments: c"0s".as_ptr() },
    ScriptFunction { call: None, name: null(), arguments: null() },
];

/// VirtualDub2 ouvre par ici.
///
/// # Safety
/// VirtualDub2 donne sa table de fonctions, et la place de quatre nombres.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn FilterModModuleInit(
    module: *mut c_void,
    functions: *const ModernFunctions,
    version: *mut c_int,
    oldest: *mut c_int,
    modern: *mut c_int,
    modern_oldest: *mut c_int,
) -> c_int {
    crate::stay_loaded();
    unsafe {
        let sizes = (size_of::<Definition>() as c_int, size_of::<ModernDefinition>() as c_int);
        ((*functions).add_filter)(module, &DEFINITION, sizes.0, &MODERN, sizes.1);
        (*version, *oldest) = (VERSION, OLDEST);
        (*modern, *modern_oldest) = (MODERN_VERSION, MODERN_OLDEST);
    }
    0
}

/// Et VirtualDub, dont il descend, par là : il ne connaît que des images de 8 bits.
///
/// # Safety
/// VirtualDub donne sa table de fonctions, et la place de deux nombres.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VirtualdubFilterModuleInit2(
    module: *mut c_void,
    functions: *const Functions,
    version: *mut c_int,
    oldest: *mut c_int,
) -> c_int {
    crate::stay_loaded();
    unsafe {
        ((*functions).add_filter)(module, &DEFINITION, size_of::<Definition>() as c_int);
        (*version, *oldest) = (VERSION, OLDEST);
    }
    0
}

/// Il n'y a rien à rendre : VirtualDub oublie de lui-même les filtres d'une bibliothèque qu'il quitte.
#[unsafe(no_mangle)]
pub extern "C" fn VirtualdubFilterModuleDeinit(_: *mut c_void, _: *const Functions) {}

/// Un fil qui a paniqué ne laisse rien ici à moitié fait.
fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Les réglages, tels que les montre le dialogue.
#[derive(Clone, PartialEq)]
struct Choices {
    /// Un rang dans `PRESETS`.
    preset: usize,
    bottom_first: bool,
    /// Une image par image, et non par trame : la cadence ne change pas.
    one_per_frame: bool,
    opencl: bool,
    /// Tous les autres, écrits comme sur la ligne de commande.
    more: String,
}

impl Default for Choices {
    fn default() -> Self {
        let preset = PRESETS.iter().position(|&preset| preset == c"Slower").unwrap();
        Choices { preset, bottom_first: false, one_per_frame: false, opencl: false, more: String::new() }
    }
}

impl Choices {
    /// Ceux d'une suite de réglages. Ce que le dialogue n'a pas en propre va dans `more`, sans un mot : une erreur s'y
    /// verra quand on s'en servira.
    fn read(text: &str) -> Choices {
        let mut choices = Choices::default();
        let others: Vec<&str> = words(text).filter(|word| !choices.take(word)).collect();
        choices.more = others.join(" ");
        choices
    }

    /// Retient un réglage, si le dialogue l'a en propre.
    fn take(&mut self, word: &str) -> bool {
        let (key, value) = word.split_once('=').unwrap_or((word, ""));
        let value = value.trim_matches('"').to_ascii_lowercase();
        let truth = value.parse::<bool>().ok();
        let preset = PRESETS.iter().position(|preset| preset.to_bytes().eq_ignore_ascii_case(value.as_bytes()));
        match (key.to_ascii_lowercase().as_str(), truth, preset, value.as_str()) {
            ("preset", _, Some(preset), _) => self.preset = preset,
            ("tff", Some(top_first), ..) => self.bottom_first = !top_first,
            ("opencl", Some(opencl), ..) => self.opencl = opencl,
            ("fpsdivisor", _, _, "1" | "2") => self.one_per_frame = value == "2",
            _ => return false,
        }
        true
    }

    fn preset(&self) -> &'static str {
        PRESETS[self.preset].to_str().unwrap()
    }

    /// Les mêmes, écrits pour `read`.
    fn write(&self) -> String {
        let quote = if self.preset().contains(' ') { "\"" } else { "" };
        let top_first = if self.bottom_first { "False" } else { "True" };
        let mut text = format!("Preset={quote}{}{quote} TFF={top_first}", self.preset());
        if self.one_per_frame {
            text += " FPSDivisor=2";
        }
        if self.opencl {
            text += " opencl=True";
        }
        format!("{text} {}", self.more).trim_end().to_string()
    }

    /// Les mêmes, en deux mots, pour la liste des filtres.
    fn summary(&self) -> String {
        let mut text = format!("{}, {}", self.preset(), if self.bottom_first { "BFF" } else { "TFF" });
        if self.one_per_frame {
            text += ", same frame rate";
        }
        if self.opencl {
            text += ", OpenCL";
        }
        if !self.more.is_empty() {
            text = format!("{text}, {}", self.more);
        }
        text
    }

    fn params(&self) -> Result<Params, String> {
        let mut p = Params {
            tff: Some(!self.bottom_first),
            fps_divisor: if self.one_per_frame { 2 } else { 1 },
            opencl: self.opencl,
            // VirtualDub place la chroma comme MPEG-2 : à gauche.
            chroma_loc: Some(ChromaLoc::Left),
            ..Params::default()
        };
        p.set("Preset", self.preset())?;
        read_settings(&self.more, &mut p)?;
        p.interlaced = p.input_type == 0;
        Ok(p)
    }
}

/// Une vidéo, vue de loin.
#[derive(Clone, Copy, PartialEq)]
struct Film {
    format: Format,
    rate: [u32; 2],
    /// Combien d'images ; un nombre négatif, si VirtualDub n'en sait rien.
    len: i64,
}

impl Film {
    fn of(bitmap: &Bitmap, layout: &Layout) -> Option<Film> {
        Some(Film { format: format_of(layout)?, rate: bitmap.rate, len: bitmap.count })
    }
}

/// Les numéros des formats, chez VirtualDub. Chacun en a quatre : en Rec. 601 puis en Rec. 709, chaque fois avec les
/// nuances d'une vidéo, puis avec toutes. QTGMC les traite de même.
const GRAY: [i32; 2] = [9, 24];
const P444: [i32; 4] = [13, 33, 26, 40];
const P422: [i32; 4] = [14, 34, 27, 41];
const P420: [i32; 4] = [15, 35, 28, 42];
/// 4:2:0, quand les lignes de chroma vont elles aussi à une trame, puis à l'autre.
const INTERLACED: [i32; 4] = [45, 46, 47, 48];
/// Et de 9 à 16 bits.
const DEEP_P444: i32 = 58;
const DEEP_P422: i32 = 59;
const DEEP_P420: i32 = 60;
const DEEP_GRAY: i32 = 61;

/// La forme des images d'un format, s'il nous convient. Au-delà de 8 bits, VirtualDub ne dit pas encore combien il y en
/// a : on en compte seize, et l'on verra à la première image.
fn format_of(layout: &Layout) -> Option<Format> {
    let (ssx, ssy, planes, depth) = match layout.format {
        n if GRAY.contains(&n) => (0, 0, 1, Depth::EIGHT),
        n if P444.contains(&n) => (0, 0, 3, Depth::EIGHT),
        n if P422.contains(&n) => (1, 0, 3, Depth::EIGHT),
        n if P420.contains(&n) || INTERLACED.contains(&n) => (1, 1, 3, Depth::EIGHT),
        DEEP_GRAY => (0, 0, 1, Depth::SIXTEEN),
        DEEP_P444 => (0, 0, 3, Depth::SIXTEEN),
        DEEP_P422 => (1, 0, 3, Depth::SIXTEEN),
        DEEP_P420 => (1, 1, 3, Depth::SIXTEEN),
        _ => return None,
    };
    let (w, h) = (usize::try_from(layout.w).ok()?, usize::try_from(layout.h).ok()?);
    Some(Format { w, h, ssx, ssy, planes, depth })
}

/// Le format de ce que nous rendons : le même, mais les images ne sont plus entrelacées, ni leur chroma.
fn progressive(format: i32) -> i32 {
    INTERLACED.iter().position(|&n| n == format).map_or(format, |i| P420[i])
}

/// Combien de bits comptent, dans des pixels qui en ont seize. VirtualDub2 le dit par la valeur du blanc : pour 10
/// bits, 1023 si la vidéo emploie toute l'échelle, et 1020, quatre fois 255, si elle suit les niveaux de la télévision.
///
/// # Safety
/// Une image de plus de 8 bits, donc chez VirtualDub2.
unsafe fn depth_of(fa: &Activation) -> Depth {
    let white = unsafe {
        let reader = fa.modern.as_ref().map_or(null_mut(), |modern| modern.reader);
        if reader.is_null() {
            return Depth::SIXTEEN;
        }
        let info = ((*(*reader).table).info)(reader, (*fa.src).pixmap);
        info.as_ref().map_or(0, |info| info.white[0])
    };
    let bits = u32::BITS - white.leading_zeros();
    Depth::new(bits).filter(|&depth| depth != Depth::EIGHT).unwrap_or(Depth::SIXTEEN)
}

/// La chaîne de QTGMC, que ses pixels tiennent sur un octet ou sur deux.
trait Chain: Send + Sync {
    /// La taille, la cadence et la longueur de ce qu'elle rend.
    fn film(&self) -> (Format, (u64, u64), usize);

    /// L'image de la source dont vient l'image `n`.
    fn origin(&self, n: usize) -> usize;

    /// Les images de la source qu'il lui faut pour rendre l'image `n`, avance comprise.
    fn window(&self, n: usize) -> Range<usize>;

    /// Rend l'image que VirtualDub attend.
    ///
    /// # Safety
    /// VirtualDub a réuni les images demandées par `prefetch`, et la place de la nôtre.
    unsafe fn render(&self, fa: &Activation, format: Format) -> Result<(), String>;
}

impl<P: Pixel> Chain for Hosted<P> {
    fn film(&self) -> (Format, (u64, u64), usize) {
        (self.clip().fmt, self.clip().fps, self.clip().len())
    }

    fn origin(&self, n: usize) -> usize {
        self.origin(n)
    }

    fn window(&self, n: usize) -> Range<usize> {
        self.window(n)
    }

    unsafe fn render(&self, fa: &Activation, format: Format) -> Result<(), String> {
        // SAFETY : les adresses et les nombres que VirtualDub vient de nous donner.
        let (n, given) = unsafe {
            let given = std::slice::from_raw_parts(fa.sources, fa.source_count as usize);
            (usize::try_from((*fa.dst).number).unwrap_or(0), given)
        };
        // Elles arrivent dans l'ordre où nous les avons demandées.
        let asked: Vec<usize> = wanted(self, n).collect();
        let fetch = |source| {
            let given = asked.iter().position(|&asked| asked == source).and_then(|i| given.get(i));
            let bitmap = given.ok_or_else(|| format!("source frame {source} was not given"))?;
            unsafe { read(&*(**bitmap).pixmap, format) }
        };
        let frame = self.render(&self.plan(n), fetch)?;
        unsafe { write(&frame, &*(*fa.dst).pixmap) }
    }
}

/// Les images à demander pour rendre l'image `n` : d'abord celle dont elle vient, car VirtualDub prend la première pour
/// la source, puis ses voisines.
fn wanted(chain: &dyn Chain, n: usize) -> impl Iterator<Item = usize> + use<> {
    let origin = chain.origin(n);
    std::iter::once(origin).chain(chain.window(n).filter(move |&source| source != origin))
}

/// Une image de VirtualDub, recopiée.
///
/// # Safety
/// Ses adresses et ses distances sont justes.
unsafe fn read<P: Pixel>(from: &Pixmap, format: Format) -> Result<Frame<P>, String> {
    let planes = planes_of(from, format)?;
    let plane = |(i, (data, pitch)): (usize, (*mut u8, isize))| unsafe { copy_in(data, pitch, format.plane_dims(i)) };
    Ok(Frame { planes: planes.into_iter().enumerate().map(plane).collect() })
}

/// La nôtre, dans la place qu'il lui a faite.
///
/// # Safety
/// Ses adresses et ses distances sont justes, et personne d'autre n'y touche.
unsafe fn write<P: Pixel>(frame: &Frame<P>, to: &Pixmap) -> Result<(), String> {
    let (w, h) = (frame.planes[0].w, frame.planes[0].h);
    let format = Format { w, h, ssx: 0, ssy: 0, planes: frame.planes.len(), depth: Depth::EIGHT };
    for (plane, (data, pitch)) in frame.planes.iter().zip(planes_of(to, format)?) {
        unsafe { copy_out(plane, data, pitch) };
    }
    Ok(())
}

/// Où sont les plans d'une image, si elle a bien la taille voulue.
fn planes_of(image: &Pixmap, format: Format) -> Result<Vec<(*mut u8, isize)>, String> {
    let planes = [(image.data, image.pitch), (image.data2, image.pitch2), (image.data3, image.pitch3)];
    let planes = planes[..format.planes].to_vec();
    if (image.w, image.h) != (format.w as i32, format.h as i32) || planes.iter().any(|(data, _)| data.is_null()) {
        return Err("a frame is not the size of the clip".into());
    }
    Ok(planes)
}

/// Ce que valent des réglages pour une vidéo : les mêmes en clair, et la chaîne, montée à blanc. Elle dit ce qui
/// sortira, et ce qu'il lui faudra, mais ne calcule rien : elle laisse la carte graphique en paix.
fn prepare(choices: &Choices, film: &Film) -> Result<(Params, Box<dyn Chain>), String> {
    let p = choices.params()?;
    let chain = mount(film, &Params { opencl: false, ..p.clone() })?;
    Ok((p, chain))
}

/// Monte la chaîne pour cette vidéo.
fn mount(film: &Film, p: &Params) -> Result<Box<dyn Chain>, String> {
    fn chain<P: Pixel>(film: &Film, p: &Params) -> Result<Box<dyn Chain>, String> {
        let fps = (film.rate[0].into(), film.rate[1].into());
        if fps.0 == 0 || fps.1 == 0 {
            return Err("the frame rate is unknown".into());
        }
        // D'une vidéo sans fin connue, on dit qu'elle est très longue.
        let len = usize::try_from(film.len).unwrap_or(i32::MAX as usize);
        Ok(Box::new(Hosted::<P>::new(film.format, fps, len, p)?.fed_by(MOST)?))
    }
    if film.format.depth == Depth::EIGHT { chain::<u8>(film, p) } else { chain::<u16>(film, p) }
}

/// Ce que [`prepare`] a dit d'une vidéo et de réglages, ou ce qui l'en a empêchée.
struct Made {
    choices: Choices,
    film: Film,
    chain: Result<(Params, Box<dyn Chain>), String>,
}

/// Une chaîne qui travaille, la forme de ses images, et la décision dont elle est née.
struct Working {
    made: Arc<Made>,
    format: Format,
    chain: Box<dyn Chain>,
}

/// Un filtre posé sur une vidéo.
///
/// VirtualDub nous parle de plusieurs fils : l'un nous demande ce qu'il faudra pour les images suivantes, pendant qu'un
/// autre attend celle du moment. Ce qui sert au calcul est donc à part, sous son propre verrou.
#[derive(Default)]
struct Instance {
    choices: Mutex<Choices>,
    made: Mutex<Option<Arc<Made>>>,
    /// La chaîne qui travaille, montée à la première image, et rendue quand VirtualDub s'arrête.
    working: Mutex<Option<Working>>,
    /// Le texte de la dernière erreur, que VirtualDub vient lire où il est.
    error: Mutex<CString>,
}

/// Le filtre dont on nous parle.
///
/// # Safety
/// VirtualDub nous rend les octets que `init` ou `copy` ont remplis.
unsafe fn instance<'a>(fa: *const Activation) -> &'a Instance {
    unsafe { &**(*fa).data.cast::<*const Instance>() }
}

impl Instance {
    /// Ce qu'on fera de cette vidéo. VirtualDub nous la représente sans cesse : on ne recommence que si elle a changé,
    /// ou nos réglages.
    fn decide(&self, film: Film) -> Arc<Made> {
        let choices = lock(&self.choices).clone();
        let mut made = lock(&self.made);
        if let Some(made) = made.as_ref().filter(|made| made.film == film && made.choices == choices) {
            return made.clone();
        }
        let chain = guarded(|| prepare(&choices, &film));
        made.insert(Arc::new(Made { choices, film, chain })).clone()
    }

    fn made(&self) -> Result<Arc<Made>, String> {
        lock(&self.made).clone().ok_or_else(|| "the format of the video is unknown".into())
    }

    /// # Safety
    /// VirtualDub a réuni les images demandées par `prefetch`, et la place de la nôtre.
    unsafe fn render(&self, fa: &Activation) -> Result<(), String> {
        let made = self.made()?;
        let (p, _) = made.chain.as_ref().map_err(String::clone)?;
        let mut working = lock(&self.working);
        let working = match working.take().filter(|working| Arc::ptr_eq(&working.made, &made)) {
            Some(same) => working.insert(same),
            None => {
                let mut film = made.film;
                if film.format.depth != Depth::EIGHT {
                    film.format.depth = unsafe { depth_of(fa) };
                }
                let chain = mount(&film, p)?;
                working.insert(Working { made: made.clone(), format: film.format, chain })
            }
        };
        unsafe { working.chain.render(fa, working.format) }
    }

    /// Rien si tout va bien ; sinon l'adresse du texte, qui reste là jusqu'à l'erreur suivante.
    fn report(&self, done: Result<(), String>) -> *const c_char {
        let Err(text) = done else { return null() };
        let text = format!("QTGMC: {}", text.trim_start_matches("QTGMC: ").replace('\0', ""));
        let mut error = lock(&self.error);
        *error = CString::new(text).unwrap();
        error.as_ptr()
    }
}

// SAFETY, pour toutes les fonctions qui suivent : VirtualDub les appelle avec un filtre vivant, dont les adresses sont
// bonnes le temps de l'appel.

unsafe extern "C" fn init(fa: *mut Activation, _: *const Functions) -> c_int {
    unsafe { settle((*fa).data, Choices::default()) };
    0
}

/// Range un nouveau filtre dans les octets que VirtualDub nous garde.
unsafe fn settle(data: *mut c_void, choices: Choices) {
    let instance = Instance { choices: Mutex::new(choices), ..Instance::default() };
    unsafe { data.cast::<*const Instance>().write(Box::into_raw(Box::new(instance))) };
}

unsafe extern "C" fn copy(
    fa: *mut Activation,
    _: *const Functions,
    data: *mut c_void,
    _: *mut Activation,
    _: *const Functions,
) {
    unsafe {
        let choices = lock(&instance(fa).choices).clone();
        settle(data, choices);
    }
}

unsafe extern "C" fn deinit(fa: *mut Activation, _: *const Functions) {
    unsafe {
        let data = (*fa).data.cast::<*mut Instance>();
        if !(*data).is_null() {
            drop(Box::from_raw(data.replace(null_mut())));
        }
    }
}

unsafe extern "C" fn param(fa: *mut Activation, _: *const Functions) -> c_long {
    const SWAP_BUFFERS: c_long = 1;
    const SUPPORTS_ALTFORMATS: c_long = 4;
    const NOT_SUPPORTED: c_long = -1;
    let done = guarded(|| unsafe {
        let (src, dst) = (&*(*fa).src, &mut *(*fa).dst);
        let Some(film) = Film::of(src, &*src.layout) else { return Ok(NOT_SUPPORTED) };
        // Que l'hôte range à sa guise l'image que nous rendrons. Depuis la 1.10, il nous tend déjà ce zéro ; avant, il
        // nous tendait les distances de la source.
        let layout = &mut *dst.layout;
        layout.pitch = 0;
        // Un réglage impossible n'est pas la faute du format. On laisse passer la vidéo telle quelle, et `start` dira
        // ce qui ne va pas.
        if let Ok((_, chain)) = &instance(fa).decide(film).chain {
            let (format, fps, len) = chain.film();
            let rate = [fps.0, fps.1].map(u32::try_from);
            let [Ok(num), Ok(den)] = rate else { return Err("the frame rate is out of range".into()) };
            (layout.w, layout.h) = (format.w as i32, format.h as i32);
            layout.format = progressive(layout.format);
            (dst.rate, dst.count) = ([num, den], if film.len < 0 { film.len } else { len as i64 });
        }
        Ok(SWAP_BUFFERS | SUPPORTS_ALTFORMATS)
    });
    done.unwrap_or(NOT_SUPPORTED)
}

unsafe extern "C" fn prefetch(
    fa: *const Activation,
    _: *const Functions,
    n: i64,
    prefetcher: *mut Prefetcher,
) -> bool {
    let done = guarded(|| unsafe {
        let made = instance(fa).made()?;
        let (_, chain) = made.chain.as_ref().map_err(String::clone)?;
        let (table, n) = (&*(*prefetcher).table, usize::try_from(n).unwrap_or(0));
        for source in wanted(chain.as_ref(), n).take(MOST) {
            (table.frame)(prefetcher, 0, source as i64, 0);
        }
        (table.origin)(prefetcher, 0, chain.origin(n) as i64);
        Ok(())
    });
    done.is_ok()
}

// Une exception de VirtualDub traverse les deux fonctions qui suivent. Elles n'ont donc rien à rendre elles-mêmes au
// moment où elles l'appellent.

unsafe extern "C-unwind" fn start(fa: *mut Activation, ff: *const Functions) -> c_int {
    unsafe {
        let error = check(fa);
        if !error.is_null() {
            ((*ff).except)(c"%s".as_ptr(), error);
        }
    }
    0
}

/// Ce qui empêche le filtre de partir, s'il y a quelque chose.
#[inline(never)]
unsafe fn check(fa: *const Activation) -> *const c_char {
    let instance = unsafe { instance(fa) };
    instance.report(instance.made().and_then(|made| made.chain.as_ref().map(|_| ()).map_err(String::clone)))
}

unsafe extern "C-unwind" fn run(fa: *const Activation, ff: *const Functions) -> c_int {
    unsafe {
        let error = picture(fa);
        if !error.is_null() {
            ((*ff).except)(c"%s".as_ptr(), error);
        }
    }
    0
}

/// Rend l'image, ou dit pourquoi l'on n'a pas pu.
#[inline(never)]
unsafe fn picture(fa: *const Activation) -> *const c_char {
    unsafe {
        let instance = instance(fa);
        instance.report(guarded(|| instance.render(&*fa)))
    }
}

unsafe extern "C" fn end(fa: *mut Activation, _: *const Functions) -> c_int {
    *lock(&unsafe { instance(fa) }.working) = None;
    0
}

/// VirtualDub a changé quelque chose en amont : ce que nous gardons des images d'avant ne vaut plus.
unsafe extern "C" fn event(fa: *const Activation, _: *const Functions, event: u32, _: *const c_void) -> bool {
    const INVALIDATE_CACHES: u32 = 1;
    if event == INVALIDATE_CACHES {
        *lock(&unsafe { instance(fa) }.working) = None;
    }
    false
}

unsafe extern "C" fn configure(fa: *mut Activation, _: *const Functions, parent: Window) -> c_int {
    let (instance, preview) = unsafe { (instance(fa), (*fa).preview) };
    let accepted = guarded(|| Ok(panel::open(parent, &instance.choices, preview)));
    c_int::from(accepted != Ok(true))
}

unsafe extern "C" fn text(fa: *const Activation, _: *const Functions, to: *mut c_char, size: c_int) {
    let text = format!(" ({})", lock(&unsafe { instance(fa) }.choices).summary());
    unsafe { hand_over(&text, to, size) };
}

unsafe extern "C" fn script_text(
    fa: *mut Activation,
    _: *const Functions,
    to: *mut c_char,
    size: c_int,
) -> bool {
    let settings = lock(&unsafe { instance(fa) }.choices).write();
    let text = format!("Config(\"{}\")", settings.replace('\\', "\\\\").replace('"', "\\\""));
    unsafe { hand_over(&text, to, size) }
}

/// Écrit un texte dans la place que VirtualDub nous donne. Trop long, il est coupé.
unsafe fn hand_over(text: &str, to: *mut c_char, size: c_int) -> bool {
    let room = (size.max(1) - 1) as usize;
    let len = (0..=room.min(text.len())).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
    if size > 0 {
        // SAFETY : `len` octets et un zéro tiennent dans `size`.
        unsafe {
            to.copy_from_nonoverlapping(text.as_ptr().cast(), len);
            to.add(len).write(0);
        }
    }
    len == text.len()
}

/// Un script règle le filtre.
unsafe extern "C" fn config(_: *mut c_void, fa: *mut Activation, values: *const ScriptValue, _: c_int) {
    unsafe {
        let text = CStr::from_ptr(*(*values).text).to_string_lossy();
        *lock(&instance(fa).choices) = Choices::read(&text);
    }
}
