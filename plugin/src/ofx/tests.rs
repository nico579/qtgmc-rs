//! Un faux logiciel de montage, pour essayer la porte sans en avoir un vrai.
//!
//! Il pose un petit film dans un montage, appelle le greffon par la même fonction et dans le même ordre que les vrais,
//! et compare ce qu'il en reçoit aux images du programme. Il est aussi pointilleux que la norme : il ne donne une image
//! que si le greffon l'avait demandée d'avance, et compte celles qu'on ne lui rend pas.

use super::api::*;
use super::chains::{age, count, forget, tidy};
use super::colour::{Matrix, Sample, halve, widen};
use super::{Level, OfxGetNumberOfPlugins, OfxGetPlugin, RECENT};
use crate::sample;
use qtgmc::clip::Format;
use qtgmc::pixel::Depth;
use qtgmc::plane::{Frame, Plane};
use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// Ce que répond un hôte à qui lui parle d'une chose qu'il ne connaît pas.
const UNKNOWN: Status = 3;
const BAD_HANDLE: Status = 9;

const FILM: Format = Format { w: 96, h: 64, ssx: 1, ssy: 0, planes: 3, depth: Depth::EIGHT };

fn film(len: usize, light: usize) -> Vec<Arc<Frame>> {
    sample::film(FILM, len, light)
}

/// La même image, à quelques arrondis près.
fn roughened(frame: &Frame) -> Arc<Frame> {
    let mut frame = frame.clone();
    frame.planes.iter_mut().for_each(|plane| plane.data_mut().iter_mut().step_by(1009).for_each(|v| *v += 1));
    Arc::new(frame)
}

/// La même, sur seize bits.
fn deepened(frame: &Frame) -> Arc<Frame<u16>> {
    sample::deepened(frame, Depth::SIXTEEN)
}

/// Ce que le programme fait de ce film.
fn whole<P: Level>(film: &[Arc<Frame<P>>], given: &[(&str, &str)]) -> Vec<Arc<Frame<P>>> {
    sample::whole(Format { depth: P::DEPTH, ..FILM }, film, given)
}

/// Les lignes d'une image dans les couleurs de l'hôte : il élargit la chroma, et range tout de bas en haut.
fn show<P: Level, S: Sample>(matrix: &Matrix, frame: &Frame<P>, pixels: &mut [S]) {
    for (y, row) in pixels.as_chunks_mut::<{ 96 * 4 }>().0.iter_mut().take(64).enumerate() {
        let (mut u, mut v) = ([P::default(); 96], [P::default(); 96]);
        widen(frame.planes[1].row(63 - y), &mut u);
        widen(frame.planes[2].row(63 - y), &mut v);
        matrix.write_row::<P, S, 4>([frame.planes[0].row(63 - y), &u, &v], row);
    }
}

/// Le chemin inverse.
fn read<P: Level, S: Sample>(matrix: &Matrix, pixels: &[S]) -> Frame<P> {
    let mut planes = [96, 48, 48].map(|w| vec![P::default(); w * 64]);
    for (y, row) in pixels.as_chunks::<{ 96 * 4 }>().0.iter().take(64).enumerate() {
        let (mut u, mut v) = ([P::default(); 96], [P::default(); 96]);
        let y = 63 - y;
        matrix.read_row::<P, S, 4>(row, [&mut planes[0][96 * y..96 * (y + 1)], &mut u, &mut v]);
        halve(&u, &mut planes[1][48 * y..48 * (y + 1)]);
        halve(&v, &mut planes[2][48 * y..48 * (y + 1)]);
    }
    Frame { planes: planes.into_iter().map(|plane| Plane::from_vec(plane.len() / 64, 64, plane)).collect() }
}

enum Value {
    Int(c_int),
    Double(f64),
    Text(CString),
    Pointer(*mut c_void),
}

/// Des propriétés, rangées par nom et par rang.
#[derive(Default)]
struct Set(Mutex<HashMap<(String, c_int), Value>>);

impl Set {
    fn with(self, name: &str, values: impl IntoIterator<Item = Value>) -> Set {
        for (i, value) in values.into_iter().enumerate() {
            self.0.lock().unwrap().insert((name.into(), i as c_int), value);
        }
        self
    }

    fn handle(&self) -> Handle {
        (&raw const *self).cast_mut().cast()
    }

    fn int(&self, name: &str) -> Option<c_int> {
        self.read(name, 0, |value| if let Value::Int(n) = value { Some(*n) } else { None })
    }

    fn double(&self, name: &str, index: c_int) -> Option<f64> {
        self.read(name, index, |value| if let Value::Double(n) = value { Some(*n) } else { None })
    }

    fn pointer(&self, name: &str) -> Option<*mut c_void> {
        self.read(name, 0, |value| if let Value::Pointer(p) = value { Some(*p) } else { None })
    }

    fn text(&self, name: &str, index: c_int) -> Option<String> {
        self.read(name, index, |v| if let Value::Text(s) = v { Some(s.to_string_lossy().into_owned()) } else { None })
    }

    fn read<T>(&self, name: &str, index: c_int, f: impl FnOnce(&Value) -> Option<T>) -> Option<T> {
        self.0.lock().unwrap().get(&(name.to_string(), index)).and_then(f)
    }
}

unsafe fn put(set: Handle, name: *const c_char, index: c_int, value: Value) -> Status {
    let (set, name) = unsafe { (&*set.cast::<Set>(), CStr::from_ptr(name)) };
    set.0.lock().unwrap().insert((name.to_string_lossy().into(), index), value);
    OK
}

/// Lit une propriété ; une absente ou d'un autre type est une erreur, comme chez les vrais hôtes.
unsafe fn take<T>(set: Handle, name: *const c_char, i: c_int, to: *mut T, f: impl Fn(&Value) -> Option<T>) -> Status {
    let (set, name) = unsafe { (&*set.cast::<Set>(), CStr::from_ptr(name)) };
    match set.read(&name.to_string_lossy(), i, f) {
        Some(value) => {
            unsafe { *to = value };
            OK
        }
        None => UNKNOWN,
    }
}

unsafe extern "C" fn set_pointer(set: Handle, name: *const c_char, i: c_int, value: *mut c_void) -> Status {
    unsafe { put(set, name, i, Value::Pointer(value)) }
}
unsafe extern "C" fn set_string(set: Handle, name: *const c_char, i: c_int, value: *const c_char) -> Status {
    unsafe { put(set, name, i, Value::Text(CStr::from_ptr(value).into())) }
}
unsafe extern "C" fn set_double(set: Handle, name: *const c_char, i: c_int, value: f64) -> Status {
    unsafe { put(set, name, i, Value::Double(value)) }
}
unsafe extern "C" fn set_int(set: Handle, name: *const c_char, i: c_int, value: c_int) -> Status {
    unsafe { put(set, name, i, Value::Int(value)) }
}
unsafe extern "C" fn get_pointer(set: Handle, name: *const c_char, i: c_int, to: *mut *mut c_void) -> Status {
    unsafe { take(set, name, i, to, |v| if let Value::Pointer(p) = v { Some(*p) } else { None }) }
}
unsafe extern "C" fn get_string(set: Handle, name: *const c_char, i: c_int, to: *mut *mut c_char) -> Status {
    unsafe { take(set, name, i, to, |v| if let Value::Text(s) = v { Some(s.as_ptr().cast_mut()) } else { None }) }
}
unsafe extern "C" fn get_double(set: Handle, name: *const c_char, i: c_int, to: *mut f64) -> Status {
    unsafe { take(set, name, i, to, |v| if let Value::Double(n) = v { Some(*n) } else { None }) }
}
unsafe extern "C" fn get_int(set: Handle, name: *const c_char, i: c_int, to: *mut c_int) -> Status {
    unsafe { take(set, name, i, to, |v| if let Value::Int(n) = v { Some(*n) } else { None }) }
}

static PROPERTY: PropertySuite = PropertySuite {
    set_pointer,
    set_string,
    set_double,
    set_int,
    set_n: [None; 4],
    get_pointer,
    get_string,
    get_double,
    get_int,
    get_n: [None; 4],
    reset: None,
    get_dimension: None,
};

/// Le montage, et l'effet qu'on y a posé.
struct Editor {
    /// Comment l'hôte range ses couleurs : en nombres à virgule, ou sur huit bits.
    bytes: bool,
    /// L'image du moment n'est pas faite comme ses voisines : çà et là, un arrondi les sépare.
    rough: bool,
    /// Il compte en lumière, et non en nombres de la vidéo.
    linear: bool,
    /// Le film a seize bits.
    deep: bool,
    /// Ses rendus durent si longtemps que la chaîne dont ils se servent semble oubliée.
    slow: bool,
    /// Il croise ses rendus : pendant que le greffon attend de lui une image, il lui en fait rendre une autre, par
    /// un autre fil. Voici ce qu'il en a reçu.
    crossed: Option<Mutex<Vec<(usize, Frame)>>>,
    /// Comme DaVinci Resolve, il dit le rang de l'image qu'il montre, à compter de celui-ci. Et quand on lui demande
    /// une voisine, il compte en images de la source, et non en instants du montage.
    rank: Option<c_int>,
    /// Pour ses aperçus, il ne prépare que les images qu'il montrera, dont voici la dernière. Si on lui demande une
    /// voisine d'après, il redonne celle-là, sans le dire.
    stock: Option<usize>,
    film: Mutex<Vec<Arc<Frame>>>,
    /// De quelle moitié d'image part le clip : 1 si on l'a coupé au milieu de la première.
    cut: usize,
    /// Combien d'instants dure une image de la source : 2 dans un montage deux fois plus rapide.
    twice: usize,
    first: usize,
    last: usize,
    effect: Set,
    /// Le nom de chaque réglage et de chaque clip, avec ses propriétés. Leur adresse ne change pas.
    named: Mutex<HashMap<String, Box<Named>>>,
    complaint: Mutex<Option<String>>,
}

/// Ce qu'un fil de l'hôte est en train de rendre.
struct Job {
    /// Les instants que le greffon a promis de ne pas dépasser.
    promised: Cell<(f64, f64)>,
    /// L'image à remplir.
    out: Cell<Handle>,
    /// Combien d'images on lui a prêtées, qu'il n'a pas encore rendues.
    lent: Cell<usize>,
    /// L'instant qu'on rend, et combien d'images de la source on a prêtées depuis le début.
    now: Cell<f64>,
    total: Cell<usize>,
    /// Ce rendu est né pendant un autre.
    nested: Cell<bool>,
}

thread_local! {
    static JOB: Job = const {
        Job {
            promised: Cell::new((0.0, 0.0)),
            out: Cell::new(null_mut()),
            lent: Cell::new(0),
            now: Cell::new(0.0),
            total: Cell::new(0),
            nested: Cell::new(false),
        }
    };
}

struct Named {
    editor: *const Editor,
    name: String,
    set: Set,
}

/// Une image de l'hôte : ses propriétés, et ses pixels, de bas en haut.
struct Shown {
    set: Set,
    pixels: Vec<f32>,
}

const EFFECT: EffectSuite = EffectSuite {
    get_property_set: {
        unsafe extern "C" fn f(effect: Handle, to: *mut Handle) -> Status {
            let Some(editor) = (unsafe { effect.cast::<Editor>().as_ref() }) else { return BAD_HANDLE };
            unsafe { *to = editor.effect.handle() };
            OK
        }
        f
    },
    get_param_set: {
        unsafe extern "C" fn f(effect: Handle, to: *mut Handle) -> Status {
            unsafe { *to = effect };
            OK
        }
        f
    },
    clip_define: define_clip,
    clip_get_handle: find,
    clip_get_property_set: {
        unsafe extern "C" fn f(clip: Handle, to: *mut Handle) -> Status {
            unsafe { *to = (*clip.cast::<Named>()).set.handle() };
            OK
        }
        f
    },
    clip_get_image,
    clip_release_image: {
        unsafe extern "C" fn f(image: Handle) -> Status {
            unsafe {
                let shown = (*image.cast::<Set>()).pointer("shown").unwrap().cast::<Shown>();
                let lent = JOB.with(|job| job.lent.replace(job.lent.get() - 1));
                assert!(lent > 0, "une image rendue deux fois");
                if image != JOB.with(|job| job.out.get()) {
                    drop(Box::from_raw(shown));
                }
            }
            OK
        }
        f
    },
    clip_get_region_of_definition: None,
    abort: {
        unsafe extern "C" fn f(_: Handle) -> c_int {
            0
        }
        f
    },
    image_memory: [None; 4],
};
static EFFECTS: EffectSuite = EFFECT;

unsafe extern "C" fn define_clip(effect: Handle, name: *const c_char, to: *mut Handle) -> Status {
    let editor = unsafe { &*effect.cast::<Editor>() };
    editor.define(unsafe { CStr::from_ptr(name) }, to)
}

unsafe extern "C" fn define_param(set: Handle, _: *const c_char, name: *const c_char, to: *mut Handle) -> Status {
    let editor = unsafe { &*set.cast::<Editor>() };
    editor.define(unsafe { CStr::from_ptr(name) }, to)
}

/// Un clip ou un réglage, d'après son nom.
unsafe extern "C" fn find(effect: Handle, name: *const c_char, to: *mut Handle, _: *mut Handle) -> Status {
    let (editor, name) = unsafe { (&*effect.cast::<Editor>(), CStr::from_ptr(name)) };
    let named = editor.named.lock().unwrap();
    let Some(found) = named.get(&*name.to_string_lossy()) else { return BAD_HANDLE };
    unsafe { *to = (&raw const **found).cast_mut().cast() };
    OK
}

unsafe extern "C" fn clip_get_image(clip: Handle, time: f64, _: *const f64, to: *mut Handle) -> Status {
    let clip = unsafe { &*clip.cast::<Named>() };
    let editor = unsafe { &*clip.editor };
    let set = if clip.name == "Output" {
        JOB.with(|job| job.out.get())
    } else {
        let (from, until) = JOB.with(|job| job.promised.get());
        assert!((from..=until).contains(&time), "instant {time}, hors de {from}..{until}");
        if let Some(crossed) = &editor.crossed
            && !JOB.with(|job| job.nested.get())
        {
            crossed.lock().unwrap().push(editor.cross());
        }
        let Some(shown) = editor.show(time) else { return FAILED };
        JOB.with(|job| job.total.set(job.total.get() + 1));
        unsafe { (*Box::into_raw(shown)).set.handle() }
    };
    JOB.with(|job| job.lent.set(job.lent.get() + 1));
    unsafe { *to = set };
    OK
}

static PARAMETER: ParameterSuite = ParameterSuite {
    define: define_param,
    get_handle: find,
    property_sets: [None; 2],
    get_value: {
        unsafe extern "C" fn f(param: Handle, mut to: ...) -> Status {
            let param = unsafe { &*param.cast::<Named>() };
            let to = unsafe { to.next_arg::<*mut c_void>() };
            match param.set.0.lock().unwrap().get(&("OfxParamPropDefault".to_string(), 0)) {
                Some(Value::Int(n)) => unsafe { *to.cast::<c_int>() = *n },
                Some(Value::Text(s)) => unsafe { *to.cast::<*const c_char>() = s.as_ptr() },
                _ => return FAILED,
            }
            OK
        }
        f
    },
    rest: [None; 13],
};

static MESSAGE: MessageSuite = MessageSuite {
    message: None,
    set_persistent: {
        type Text = *const c_char;
        unsafe extern "C" fn f(effect: Handle, _: Text, _: Text, format: Text, mut args: ...) -> Status {
            unsafe {
                assert_eq!(CStr::from_ptr(format), c"%s");
                let why = CStr::from_ptr(args.next_arg::<*const c_char>()).to_string_lossy().into_owned();
                *(*effect.cast::<Editor>()).complaint.lock().unwrap() = Some(why);
            }
            OK
        }
        f
    },
    clear_persistent: {
        unsafe extern "C" fn f(effect: Handle) -> Status {
            unsafe { *(*effect.cast::<Editor>()).complaint.lock().unwrap() = None };
            OK
        }
        f
    },
};

unsafe extern "C" fn fetch_suite(_: Handle, name: *const c_char, version: c_int) -> *const c_void {
    match (unsafe { CStr::from_ptr(name) }.to_bytes(), version) {
        (b"OfxPropertySuite", 1) => (&raw const PROPERTY).cast(),
        (b"OfxImageEffectSuite", 1) => (&raw const EFFECTS).cast(),
        (b"OfxParameterSuite", 1) => (&raw const PARAMETER).cast(),
        (b"OfxMessageSuite", 2) => (&raw const MESSAGE).cast(),
        _ => null(),
    }
}

/// L'action `name`, demandée au greffon par sa seule porte.
fn act(name: &CStr, effect: Handle, in_args: &Set, out_args: &Set) -> Status {
    unsafe { ((*OfxGetPlugin(0)).main_entry)(name.as_ptr(), effect, in_args.handle(), out_args.handle()) }
}

impl Editor {
    /// Un montage où l'on pose `film`. L'effet s'y présente, puis s'y installe.
    fn new(film: Vec<Arc<Frame>>, twice: usize, cut: usize, bytes: bool) -> Box<Editor> {
        let (first, last) = (0, film.len() * twice - cut - 1);
        let editor = Box::new(Editor {
            bytes,
            rough: false,
            linear: false,
            deep: false,
            slow: false,
            crossed: None,
            rank: None,
            stock: None,
            film: Mutex::new(film),
            cut,
            twice,
            first,
            last,
            effect: Set::default(),
            named: Mutex::default(),
            complaint: Mutex::default(),
        });

        static HOST: Mutex<Option<usize>> = Mutex::new(None);
        let host = *HOST.lock().unwrap().get_or_insert_with(|| {
            let props = Set::default().with("OfxImageEffectPropTemporalClipAccess", [Value::Int(1)]);
            let props = props.with("OfxImageEffectPropSetableFrameRate", [Value::Int(1)]);
            let host = Host { props: Box::leak(Box::new(props)).handle(), fetch_suite };
            Box::into_raw(Box::new(host)) as usize
        });
        assert_eq!(OfxGetNumberOfPlugins(), 1);
        assert!(OfxGetPlugin(1).is_null());
        unsafe { ((*OfxGetPlugin(0)).set_host)(host as *mut Host) };
        let (none, effect) = (Set::default(), editor.handle());
        let names = [c"OfxActionLoad", c"OfxActionDescribe", c"OfxImageEffectActionDescribeInContext"];
        names.iter().for_each(|name| assert_eq!(act(name, effect, &none, &none), OK, "{name:?}"));
        let range = [first, last].map(|n| Value::Double(n as f64));
        let source = std::mem::take(&mut editor.named.lock().unwrap().get_mut("Source").unwrap().set);
        assert_eq!(source.text("OfxImageClipPropFieldExtraction", 0).as_deref(), Some("OfxFieldBoth"));
        let source = source.with("OfxImageEffectPropFrameRange", range);
        let source = source.with("OfxImageEffectPropFrameRate", [Value::Double(25.0 * twice as f64)]);
        editor.named.lock().unwrap().get_mut("Source").unwrap().set = source;
        assert_eq!(act(c"OfxActionCreateInstance", effect, &none, &none), OK);
        editor
    }

    fn handle(&self) -> Handle {
        (&raw const *self).cast_mut().cast()
    }

    fn define(&self, name: &CStr, to: *mut Handle) -> Status {
        let name = name.to_string_lossy().into_owned();
        let named = Box::new(Named { editor: self, name: name.clone(), set: Set::default() });
        unsafe { *to = named.set.handle() };
        self.named.lock().unwrap().insert(name, named);
        OK
    }

    fn choose(&self, name: &str, value: Value) {
        let named = self.named.lock().unwrap();
        named[name].set.0.lock().unwrap().insert(("OfxParamPropDefault".into(), 0), value);
    }

    /// Comme Baselight, il ne dit pas où finit le clip ; et au-delà, il n'a rien à donner.
    fn hide_the_end(&mut self) {
        self.last = 1_000_000_000;
        let named = self.named.lock().unwrap();
        let mut source = named["Source"].set.0.lock().unwrap();
        source.insert(("OfxImageEffectPropFrameRange".into(), 1), Value::Double(0.0));
    }

    fn matrix<P: Level>(&self) -> Matrix {
        Matrix::new(false, self.bytes, self.linear, P::DEPTH)
    }

    /// L'image de la source que montre le montage à cet instant.
    fn image_at(&self, time: f64) -> usize {
        (time as usize + self.cut) / self.twice
    }

    /// Ce que montre le clip à cet instant : de bas en haut, et en couleurs.
    fn show(&self, time: f64) -> Option<Box<Shown>> {
        let film = self.film.lock().unwrap();
        let now = JOB.with(|job| job.now.get());
        if self.slow && time != now {
            forget(film.len());
        }
        let image = match self.rank {
            Some(_) => (self.image_at(now) as f64 + time - now) as usize,
            None => self.image_at(time),
        };
        let mut frame = film.get(self.stock.map_or(image, |last| image.min(last)))?;
        let rounded = roughened(frame);
        if self.rough && time == now {
            frame = &rounded;
        }
        let mut shown = Shown::new(self.bytes, 0.25);
        if self.deep {
            show(&self.matrix::<u16>(), &deepened(frame), &mut shown.pixels);
        } else if self.bytes {
            show(&self.matrix::<u8>(), frame, bytes_of(&mut shown.pixels));
        } else {
            show(&self.matrix::<u8>(), frame, &mut shown.pixels);
        }
        Some(shown)
    }

    /// Fait rendre l'image suivante par un autre fil, et l'attend.
    fn cross(&self) -> (usize, Frame) {
        let now = JOB.with(|job| job.now.get()) as usize;
        let time = if now < self.last { now + 1 } else { self.first };
        let editor = self.handle() as usize;
        let (done, wait) = mpsc::channel();
        thread::spawn(move || {
            JOB.with(|job| job.nested.set(true));
            // SAFETY : le montage attend ce fil, ou s'arrête tout à fait.
            let editor = unsafe { &*(editor as *const Editor) };
            done.send(editor.render(time).unwrap()).unwrap();
        });
        let frame = wait.recv_timeout(Duration::from_secs(60));
        (time, frame.expect("le greffon garde un verrou pendant qu'il demande une image"))
    }

    /// Demande une image, et la relit sur huit bits.
    fn render(&self, time: usize) -> Result<Frame, String> {
        self.render_as::<u8>(time)
    }

    /// Demande une image, comme un vrai : d'abord ce qu'il faudra, puis l'image.
    fn render_as<P: Level>(&self, time: usize) -> Result<Frame<P>, String> {
        let args = Set::default().with("OfxPropTime", [Value::Double(time as f64)]);
        let args = args.with("OfxImageEffectPropRenderScale", [Value::Double(1.0), Value::Double(1.0)]);
        let args = match self.rank {
            Some(first) => {
                let rank = first + self.image_at(time as f64) as c_int;
                args.with("OfxImageEffectPropSrcFrame", [Value::Int(rank)])
            }
            None => args,
        };
        let needed = Set::default();
        let answer = act(c"OfxImageEffectActionGetFramesNeeded", self.handle(), &args, &needed);
        let promised = match answer {
            OK => {
                let range = |i| needed.double("OfxImageClipPropFrameRange_Source", i).unwrap();
                assert!(range(0) >= self.first as f64 && range(1) <= self.last as f64);
                (range(0), range(1))
            }
            // À défaut, l'image du moment et rien d'autre.
            status => {
                assert_eq!(status, REPLY_DEFAULT);
                (time as f64, time as f64)
            }
        };
        assert_eq!(act(c"OfxImageEffectActionIsIdentity", self.handle(), &args, &Set::default()), REPLY_DEFAULT);
        let mut out = Shown::new(self.bytes, 7.0);
        JOB.with(|job| (job.promised.set(promised), job.out.set(out.set.handle()), job.now.set(time as f64)));
        let status = act(c"OfxImageEffectActionRender", self.handle(), &args, &Set::default());
        assert_eq!(JOB.with(|job| job.lent.get()), 0, "des images ne sont pas rendues");
        match self.complaint.lock().unwrap().clone() {
            Some(why) => {
                assert_eq!(status, FAILED);
                return Err(why);
            }
            None => assert_eq!(status, OK, "un échec sans un mot"),
        }
        if self.bytes {
            return Ok(read(&self.matrix::<P>(), bytes_of(&mut out.pixels)));
        }
        assert!(out.pixels.iter().skip(3).step_by(4).all(|&alpha| alpha == 0.25), "l'opacité a changé");
        Ok(read(&self.matrix::<P>(), &out.pixels))
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let none = Set::default();
        assert_eq!(act(c"OfxActionDestroyInstance", self.handle(), &none, &none), OK);
    }
}

impl Shown {
    fn new(bytes: bool, value: f32) -> Box<Shown> {
        let mut shown = Box::new(Shown { set: Set::default(), pixels: vec![value; 96 * 64 * 4] });
        let (depth, size) = if bytes { (c"OfxBitDepthByte", 1) } else { (c"OfxBitDepthFloat", 4) };
        let itself = Value::Pointer((&raw mut *shown).cast());
        shown.set = Set::default()
            .with("shown", [itself])
            .with("OfxImagePropData", [Value::Pointer(shown.pixels.as_mut_ptr().cast())])
            .with("OfxImagePropBounds", [0, 0, 96, 64].map(Value::Int))
            .with("OfxImagePropRowBytes", [Value::Int(96 * 4 * size)])
            .with("OfxImageEffectPropPixelDepth", [Value::Text(depth.into())])
            .with("OfxImageEffectPropComponents", [Value::Text(c"OfxImageComponentRGBA".into())]);
        shown
    }
}

/// Les mêmes pixels, vus sur huit bits.
fn bytes_of(pixels: &mut [f32]) -> &mut [u8] {
    unsafe { std::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast(), 4 * pixels.len()) }
}

/// Dans un montage deux fois plus rapide que la vidéo, chaque instant reçoit l'image d'une trame : celle du programme,
/// à l'octet près. De même si l'on a coupé le clip au milieu d'une image.
#[test]
fn a_fast_timeline_gets_an_image_per_field() {
    let film = film(16, 0);
    let expected = whole(&film, &[]);
    for cut in [0, 1] {
        let editor = Editor::new(film.clone(), 2, cut, false);
        for time in 0..=editor.last {
            assert!(editor.render(time).unwrap() == *expected[time + cut], "coupe {cut}, instant {time}");
        }
    }
}

/// Un hôte peut fabriquer de deux façons la même image. On la reconnaît, sans prendre un arrondi pour un changement :
/// chaque image de la source n'est lue d'avance qu'une fois.
#[test]
fn a_rounding_is_not_a_change() {
    // Une longueur que n'a aucun autre essai : à un arrondi près, leurs clips passeraient pour des copies de celui-ci.
    let mut film = film(18, 0);
    let mut editor = Editor::new(film.clone(), 2, 0, false);
    editor.rough = true;
    // Seule la première image est d'abord vue quand on la montre ; les autres le sont d'avance.
    film[0] = roughened(&film[0]);
    let expected = whole(&film, &[]);
    let before = JOB.with(|job| job.total.get());
    for (time, expected) in expected.iter().enumerate() {
        assert!(editor.render(time).unwrap() == **expected, "instant {time}");
    }
    // Une par instant, dix-sept d'avance, et de quoi deviner où change l'image.
    let read = JOB.with(|job| job.total.get()) - before;
    assert!(read <= 36 + 17 + 9, "{read} images lues");
}

/// Deux copies de l'effet, l'une pour les images paires, l'autre pour les impaires : une seule chaîne leur suffit, et
/// ce sont toujours les images du programme. Quand elles s'en vont, elle les attend un peu, puis s'en va aussi.
#[test]
fn copies_of_the_effect_share_a_chain() {
    let film = film(19, 0);
    let expected = whole(&film, &[]);
    let copies = [(); 2].map(|()| Editor::new(film.clone(), 2, 0, false));
    for (time, expected) in expected.iter().enumerate() {
        assert!(copies[time % 2].render(time).unwrap() == **expected, "instant {time}");
        assert_eq!(count::<u8>(19), 1, "instant {time}");
    }
    drop(copies);
    assert_eq!(count::<u8>(19), 1);
    forget(19);
    assert_eq!(count::<u8>(19), 0);
}

/// Baselight fait une copie de l'effet pour chaque image, et la jette aussitôt. Chacune reprend où en était celle
/// d'avant : la même chaîne sert d'un bout à l'autre du clip, et l'on ne redemande rien de ce qu'on a déjà lu.
#[test]
fn a_copy_may_last_one_image() {
    let film = film(27, 0);
    let expected = whole(&film, &[]);
    for cut in [0, 1] {
        let before = JOB.with(|job| job.total.get());
        for time in 0..54 - cut {
            let copy = Editor::new(film.clone(), 2, cut, false);
            assert!(copy.render(time).unwrap() == *expected[time + cut], "coupe {cut}, instant {time}");
            drop(copy);
            assert_eq!(count::<u8>(27), 1, "coupe {cut}, instant {time}");
        }
        // Une par instant, vingt-six d'avance, et de quoi deviner où change l'image.
        let read = JOB.with(|job| job.total.get()) - before;
        assert!(read <= 54 + 26 + 9, "coupe {cut} : {read} images lues");
        forget(27);
        assert_eq!(count::<u8>(27), 0);
    }
}

/// Pendant un fondu, l'hôte passe d'un clip à l'autre à chaque image. Chaque copie retrouve la chaîne de son clip.
#[test]
fn a_dissolve_keeps_two_chains() {
    let films = [film(28, 0), film(28, 30)];
    let expected = films.each_ref().map(|film| whole(film, &[]));
    let before = JOB.with(|job| job.total.get());
    for time in 10..40 {
        for (film, expected) in films.iter().zip(&expected) {
            let copy = Editor::new(film.clone(), 2, 0, false);
            assert!(copy.render(time).unwrap() == *expected[time], "instant {time}");
        }
        assert_eq!(count::<u8>(28), 2, "instant {time}");
    }
    let read = JOB.with(|job| job.total.get()) - before;
    assert!(read <= 2 * (30 + 28 + 9), "{read} images lues");
}

/// Deux clips qui se suivent montrent au même instant le même noir, qui dure. Rien ne dit que l'un soit la suite de
/// l'autre : on revoit toutes les images, et l'on s'aperçoit que non.
#[test]
fn a_still_image_proves_nothing() {
    let (mut one, mut other) = (film(29, 0), film(29, 30));
    let still = one[10].clone();
    one[8..=12].fill(still.clone());
    other[8..=12].fill(still);
    let expected = whole(&other, &[]);
    for time in 0..20 {
        Editor::new(one.clone(), 2, 0, false).render(time).unwrap();
    }
    for (time, expected) in expected.iter().enumerate().take(30).skip(20) {
        let copy = Editor::new(other.clone(), 2, 0, false);
        assert!(copy.render(time).unwrap() == **expected, "instant {time}");
    }
}

/// Si les images d'un hôte ne se suivent pas, chaque copie laisse une chaîne qui ne servira plus. Elles ne s'entassent
/// pas pour autant.
#[test]
fn chains_do_not_pile_up() {
    for light in 0..5 {
        let copy = Editor::new(film(30, 10 * light), 2, 0, false);
        copy.render(20).unwrap();
        assert!(count::<u8>(30) <= 2, "film {light}");
        drop(copy);
        assert!(count::<u8>(30) <= 2, "film {light}");
    }
    forget(30);
    // De même quand des effets s'en vont ensemble.
    let copies = [0, 10, 20, 30].map(|light| {
        let copy = Editor::new(film(30, light), 2, 0, false);
        copy.render(20).unwrap();
        copy
    });
    assert_eq!(count::<u8>(30), 4);
    drop(copies);
    assert_eq!(count::<u8>(30), 2);
}

/// Un hôte peut ne pas dire où finit le clip. Si loin qu'on prenne de l'avance, il n'en manque aucune image : tout se
/// passe comme si la dernière durait.
#[test]
fn a_host_may_hide_the_end() {
    let film = film(33, 0);
    let expected = whole(&[film.clone(), vec![film[32].clone(); 20]].concat(), &[]);
    for (time, expected) in expected.iter().enumerate().take(66).skip(30) {
        let mut copy = Editor::new(film.clone(), 2, 0, false);
        copy.hide_the_end();
        assert!(copy.render(time).unwrap() == **expected, "instant {time}");
    }
}

/// Et si son horloge repart à chaque copie, tous ses instants sont le premier. On n'y gagne rien, mais on ne se trompe
/// pas de trame.
#[test]
fn a_clock_may_start_again_with_each_copy() {
    let film = film(34, 0);
    for time in [0, 1, 0, 2, 3, 3, 2, 4, 5, 6, 7, 6] {
        let rest = film[time / 2..].to_vec();
        let expected = whole(&rest, &[]);
        let mut copy = Editor::new(rest, 2, time % 2, false);
        copy.hide_the_end();
        assert!(copy.render(0).unwrap() == *expected[time % 2], "instant {time}");
    }
}

/// Après la dernière image, l'hôte ne nous appelle plus. La chaîne s'en va tout de même.
#[test]
fn a_chain_left_behind_goes_by_itself() {
    let copy = Editor::new(film(31, 0), 2, 0, false);
    copy.render(9).unwrap();
    drop(copy);
    assert_eq!(count::<u8>(31), 1);
    age(31);
    let start = Instant::now();
    while count::<u8>(31) > 0 {
        assert!(start.elapsed() < Duration::from_secs(20), "elle est toujours là");
        thread::sleep(Duration::from_millis(50));
    }
}

/// Deux clips de même longueur et qui commencent de même passent d'abord pour des copies. Dès qu'ils diffèrent, chacun
/// a sa chaîne, et jamais une image de l'autre.
#[test]
fn a_look_alike_is_not_a_copy() {
    let (one, mut other) = (film(21, 0), film(21, 0));
    other.splice(12.., film(21, 30).into_iter().skip(12));
    let expected = [whole(&one, &[]), whole(&other, &[])];
    let clips = [one, other].map(|film| Editor::new(film, 2, 0, false));
    let mut chains = Vec::new();
    for time in 0..42 {
        for (clip, expected) in clips.iter().zip(&expected) {
            assert!(clip.render(time).unwrap() == *expected[time], "instant {time}");
        }
        chains.push(count::<u8>(21));
    }
    assert_eq!((chains[0], chains[41]), (1, 2), "{chains:?}");
}

/// On rend la chaîne d'un clip où l'on n'est pas revenu depuis longtemps. Si l'on y revient, il en a une neuve.
#[test]
fn a_forgotten_chain_is_given_back() {
    let film = film(17, 0);
    let expected = whole(&film, &[]);
    let editor = Editor::new(film, 2, 0, false);
    for (time, expected) in expected.iter().enumerate().take(16).skip(8) {
        assert!(editor.render(time).unwrap() == **expected, "instant {time}");
        assert_eq!(count::<u8>(17), 1);
        if time % 3 == 0 {
            forget(17);
            assert_eq!(count::<u8>(17), 0);
        }
    }
}

/// En 4K, un rendu peut durer plus longtemps qu'on ne garde une chaîne oisive. Celle qui vient de servir ne l'est pas.
#[test]
fn a_long_render_does_not_lose_the_chain() {
    let film = film(25, 0);
    let expected = whole(&film, &[]);
    let mut editor = Editor::new(film, 2, 0, false);
    editor.slow = true;
    for time in [24, 25, 8] {
        assert!(editor.render(time).unwrap() == *expected[time], "instant {time}");
        tidy();
        assert_eq!(count::<u8>(25), 1, "instant {time}");
    }
}

/// À la cadence de la vidéo, il n'y a qu'une image pour deux trames.
#[test]
fn a_slow_timeline_gets_an_image_per_frame() {
    let film = film(12, 0);
    let expected = whole(&film, &[("FPSDivisor", "2"), ("Preset", "Faster")]);
    let editor = Editor::new(film, 1, 0, false);
    editor.choose("preset", Value::Int(6));
    assert_eq!(editor.last + 1, expected.len());
    for (time, expected) in expected.iter().enumerate() {
        assert!(editor.render(time).unwrap() == **expected, "instant {time}");
    }
}

/// Le curseur va et vient, puis quelque chose change en amont : on suit toujours.
#[test]
fn the_cursor_goes_where_it_likes() {
    let (dark, light) = (film(24, 0), film(24, 30));
    let editor = Editor::new(dark.clone(), 2, 0, false);
    editor.choose("preset", Value::Int(6));
    let expected = [whole(&dark, &[("Preset", "Faster")]), whole(&light, &[("Preset", "Faster")])];
    for time in [20, 21, 22, 21, 20, 4, 40, 41, 41, 12] {
        assert!(editor.render(time).unwrap() == *expected[0][time], "instant {time}");
    }
    *editor.film.lock().unwrap() = light;
    for time in [12, 13, 14, 3] {
        assert!(editor.render(time).unwrap() == *expected[1][time], "instant {time}, plus clair");
    }
}

/// Un hôte qui travaille à quatre fils demande les images un peu en désordre, à un seul et même effet.
#[test]
fn several_threads_share_the_effect() {
    // SAFETY : c'est ce que fait un vrai, et ce que promet le greffon.
    struct Shared(Box<Editor>);
    unsafe impl Sync for Shared {}
    let film = film(24, 0);
    let expected = whole(&film, &[("Preset", "Faster")]);
    let editor = Shared(Editor::new(film, 2, 0, false));
    editor.0.choose("preset", Value::Int(6));
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let editor = &editor;
                loop {
                    let time = next.fetch_add(1, Ordering::SeqCst);
                    let Some(expected) = expected.get(time) else { break };
                    assert!(editor.0.render(time).unwrap() == **expected, "instant {time}");
                }
            });
        }
    });
}

/// DaVinci Resolve commence plusieurs images à la fois, et celle que nous attendons de lui peut attendre la fin d'un
/// autre rendu. Si nous l'arrêtions à un verrou, chacun attendrait l'autre, et l'export ne finirait jamais.
#[test]
fn an_image_can_be_made_while_another_waits() {
    let film = film(20, 0);
    let expected = whole(&film, &[]);
    let mut editor = Editor::new(film, 2, 0, false);
    editor.crossed = Some(Mutex::default());
    for (time, expected) in expected.iter().enumerate() {
        assert!(editor.render(time).unwrap() == **expected, "instant {time}");
    }
    let crossed = editor.crossed.take().unwrap().into_inner().unwrap();
    assert!(crossed.len() >= expected.len());
    assert!(crossed.iter().all(|(time, frame)| *frame == *expected[*time]));
}

/// Chez un hôte qui compte comme DaVinci Resolve, chaque instant reçoit l'image de sa trame, même si le clip vient du
/// milieu d'un film. Seule exception : quand on l'a coupé au milieu d'une image, rien ne le dit au premier instant.
#[test]
fn a_host_may_count_in_images() {
    let film = film(22, 0);
    let expected = whole(&film, &[]);
    for cut in [0, 1] {
        let mut editor = Editor::new(film.clone(), 2, cut, false);
        editor.rank = Some(40);
        for time in 0..=editor.last {
            let image = editor.render(time).unwrap();
            assert!(image == *expected[time + cut] || (cut, time) == (1, 0), "coupe {cut}, instant {time}");
        }
        // Une seule chaîne a suffi, ou deux quand le premier instant a trompé.
        assert!(count::<u8>(22) <= 1 + cut);
    }
}

/// Le même, quand on ne veut qu'une image pour deux trames : dans un montage à 25, ou bien à 50, où chacune sert deux
/// fois.
#[test]
fn a_host_that_counts_in_images_may_be_slow() {
    let film = film(23, 0);
    let expected = whole(&film, &[("FPSDivisor", "2")]);
    for twice in [1, 2] {
        let mut editor = Editor::new(film.clone(), twice, 0, false);
        editor.rank = Some(0);
        editor.choose("frameRate", Value::Int(2));
        for time in 0..=editor.last {
            assert!(editor.render(time).unwrap() == *expected[time / twice], "instant {time}");
        }
    }
}

/// Avant l'export, DaVinci Resolve fait un aperçu : un instant sur deux, à rebours, avec de fausses voisines au bout.
/// Rien n'en reste ensuite, même si l'on est demeuré longtemps sur la première image.
#[test]
fn a_preview_leaves_no_trace() {
    let film = film(26, 0);
    let expected = whole(&film, &[]);
    let back = |last: usize| (2..=last).rev().step_by(2).collect::<Vec<_>>();
    let long = RECENT + 6;
    // La dernière image préparée, les instants montrés, et combien de fois on revient au premier.
    for (stock, shown, stay) in [(11, back(22), 1), (6, back(12), long), (6, vec![12], long), (15, back(30), long)] {
        let mut editor = Editor::new(film.clone(), 2, 0, false);
        editor.rank = Some(0);
        editor.stock = Some(stock);
        for time in [vec![0], shown, vec![0; stay]].concat() {
            editor.render(time).unwrap();
        }
        editor.stock = None;
        let right = |time: &usize| editor.render(*time).unwrap() == *expected[*time];
        let wrong: Vec<usize> = (0..expected.len()).filter(|time| !right(time)).collect();
        assert!(wrong.is_empty(), "après un aperçu jusqu'à l'image {stock} : faux aux instants {wrong:?}");
    }
}

/// Un hôte sur huit bits, l'autre ordre des trames, et des réglages écrits à la main.
#[test]
fn the_settings_are_obeyed() {
    let film = film(10, 0);
    let editor = Editor::new(film.clone(), 2, 0, true);
    editor.choose("fieldOrder", Value::Int(2));
    editor.choose("settings", Value::Text(c"TR2=3 Sharpness=0.5".into()));
    // Ce que l'hôte montre sur huit bits n'est pas tout à fait le film : on part de ce qu'il montre.
    let matrix = Matrix::new(false, true, false, Depth::EIGHT);
    let shown = |frame: &Arc<Frame>| {
        let mut pixels = [0u8; 96 * 64 * 4];
        show(&matrix, frame, &mut pixels);
        Arc::new(read(&matrix, &pixels))
    };
    let film: Vec<_> = film.iter().map(shown).collect();
    let expected = whole(&film, &[("TFF", "False"), ("TR2", "3"), ("Sharpness", "0.5")]);
    for (time, theirs) in expected.iter().enumerate() {
        // L'image repasse par les couleurs de l'hôte, à un niveau près.
        let ours = editor.render(time).unwrap();
        let off = (0..3).flat_map(|i| ours.planes[i].data.iter().zip(theirs.planes[i].data.iter()));
        assert!(off.map(|(a, b)| a.abs_diff(*b)).max().unwrap() <= 1, "instant {time}");
    }
}

/// Quand on coche « 16 bits », rien ne se perd d'un film qui les a : ce sont les images du programme, au bit près. On
/// peut cocher et décocher au milieu du film.
#[test]
fn sixteen_bits_keep_every_shade() {
    let film = film(14, 0);
    let deep: Vec<_> = film.iter().map(|frame| deepened(frame)).collect();
    let mut editor = Editor::new(film.clone(), 2, 0, false);
    editor.deep = true;
    editor.choose("sixteenBits", Value::Int(1));
    let expected = whole(&deep, &[]);
    for (time, expected) in expected.iter().enumerate() {
        assert!(editor.render_as::<u16>(time).unwrap() == **expected, "instant {time}");
    }
    assert_eq!((count::<u8>(14), count::<u16>(14)), (0, 1));
    // L'hôte montre maintenant un film de huit bits, et la case est décochée.
    editor.deep = false;
    editor.choose("sixteenBits", Value::Int(0));
    for (time, expected) in whole(&film, &[]).iter().enumerate().skip(9) {
        assert!(editor.render(time).unwrap() == **expected, "instant {time}");
    }
}

/// Un hôte sur huit bits peut le demander aussi : on calcule finement, et l'on n'arrondit qu'à la fin.
#[test]
fn bytes_may_be_worked_on_sixteen_bits() {
    let film = film(15, 0);
    let editor = Editor::new(film.clone(), 2, 0, true);
    editor.choose("sixteenBits", Value::Int(1));
    let expected = whole(&film, &[]);
    for (time, theirs) in expected.iter().enumerate() {
        let ours = editor.render(time).unwrap();
        // Ce sont à peu près les images de huit bits : d'un calcul à l'autre, un vecteur change çà et là.
        let gaps = (0..3).flat_map(|i| ours.planes[i].data.iter().zip(theirs.planes[i].data.iter()));
        let far = gaps.filter(|(a, b)| a.abs_diff(**b) > 3).count();
        assert!(far < 96 * 64 / 20, "instant {time} : {far} pixels");
    }
}

/// Un hôte qui laisse changer la cadence : on la double nous-mêmes, et le clip dure deux fois plus d'instants.
#[test]
fn the_rate_is_doubled_where_the_host_allows_it() {
    let film = film(13, 0);
    let expected = whole(&film, &[]);
    let editor = Editor::new(film, 1, 0, false);
    editor.choose("frameRate", Value::Int(1));
    let (none, out) = (Set::default(), Set::default());
    assert_eq!(act(c"OfxImageEffectActionGetClipPreferences", editor.handle(), &none, &out), OK);
    assert_eq!(out.double("OfxImageEffectPropFrameRate", 0), Some(50.0));
    assert_eq!(act(c"OfxImageEffectActionGetTimeDomain", editor.handle(), &none, &out), OK);
    assert_eq!([0, 1].map(|i| out.double("OfxImageEffectPropFrameRange", i)), [Some(0.0), Some(25.0)]);
    for (time, expected) in expected.iter().enumerate() {
        assert!(editor.render(time).unwrap() == **expected, "instant {time}");
    }
}

/// Un logiciel de trucage compte en lumière : il suffit de le dire, et les images sont les mêmes.
#[test]
fn linear_light_gives_the_same_images() {
    let film = film(11, 0);
    let expected = whole(&film, &[]);
    let mut editor = Editor::new(film, 2, 0, false);
    editor.linear = true;
    editor.choose("light", Value::Int(2));
    for (time, expected) in expected.iter().enumerate() {
        assert!(editor.render(time).unwrap() == **expected, "instant {time}");
    }
}

/// Un réglage impossible se dit, puis s'oublie dès qu'on l'a corrigé.
#[test]
fn a_mistake_is_explained() {
    let editor = Editor::new(film(8, 0), 2, 0, false);
    for (wrong, why) in [("TR2=many", "integer"), ("TR2", "Key=Value"), ("FPSDivisor=2", "menu Images")] {
        editor.choose("settings", Value::Text(CString::new(wrong).unwrap()));
        let said = editor.render(3).unwrap_err();
        assert!(said.starts_with("QTGMC: ") && said.contains(why), "{wrong} : {said}");
    }
    editor.choose("settings", Value::Text(c"".into()));
    assert!(editor.render(3).is_ok());
}

/// Une image réduite n'a plus ses trames : l'hôte prend la source.
#[test]
fn a_small_preview_shows_the_source() {
    let editor = Editor::new(film(8, 0), 2, 0, false);
    let args = Set::default().with("OfxPropTime", [Value::Double(5.0)]);
    let args = args.with("OfxImageEffectPropRenderScale", [Value::Double(0.5), Value::Double(0.5)]);
    let answer = Set::default();
    assert_eq!(act(c"OfxImageEffectActionIsIdentity", editor.handle(), &args, &answer), OK);
    assert_eq!(answer.text("OfxPropName", 0).as_deref(), Some("Source"));
    assert_eq!(answer.double("OfxPropTime", 0), Some(5.0));
    let preferences = Set::default();
    assert_eq!(act(c"OfxImageEffectActionGetClipPreferences", editor.handle(), &args, &preferences), OK);
    assert_eq!(preferences.int("OfxImageEffectFrameVarying"), Some(1));
    assert_eq!(act(c"OfxActionUnheardOf", editor.handle(), &args, &answer), REPLY_DEFAULT);
    let null: Handle = null_mut();
    assert_ne!(act(c"OfxImageEffectActionRender", null, &args, &answer), OK);
}
