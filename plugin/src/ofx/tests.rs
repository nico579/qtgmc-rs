//! Un faux logiciel de montage, pour essayer la porte sans en avoir un vrai.
//!
//! Il pose un petit film dans un montage, appelle le greffon par la même fonction et dans le même ordre que les vrais,
//! et compare ce qu'il en reçoit aux images du programme. Il est aussi pointilleux que la norme : il ne donne une image
//! que si le greffon l'avait demandée d'avance, et compte celles qu'on ne lui rend pas.

use super::api::*;
use super::colour::Matrix;
use super::{OfxGetNumberOfPlugins, OfxGetPlugin};
use qtgmc::clip::{Clip, Format};
use qtgmc::plane::{Frame, Plane};
use qtgmc::qtgmc::{Graph, Inject, Params, chain, resolve};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Ce que répond un hôte à qui lui parle d'une chose qu'il ne connaît pas.
const UNKNOWN: Status = 3;
const BAD_HANDLE: Status = 9;

const FILM: Format = Format { w: 96, h: 64, ssx: 0, ssy: 0, planes: 3 };

/// Des motifs qui glissent, un peu plus clairs si l'on veut, assez doux pour qu'on puisse les suivre, et peu colorés :
/// des couleurs vives ne tiendraient pas dans le rouge, le vert et le bleu d'un hôte sur huit bits.
fn film(len: usize, light: usize) -> Vec<Arc<Frame>> {
    let pixel = |n: usize, plane: usize, x: usize, y: usize| {
        let (x, y) = ((x + 2 * n + plane) as i32, (y + n) as i32);
        let bumps = (x % 32 - 16).pow(2) / 3 + (y % 24 - 12).pow(2) / 3;
        if plane == 0 { (50 + light as i32 + bumps) as u8 } else { (120 + bumps / 8) as u8 }
    };
    let plane = |n, i| Plane::from_rows(96, 64, |y, row| (0..96).for_each(|x| row[x] = pixel(n, i, x, y)));
    (0..len).map(|n| Arc::new(Frame { planes: (0..3).map(|i| plane(n, i)).collect() })).collect()
}

/// Ce que le programme fait de ce film.
fn whole(film: &[Arc<Frame>], given: &[(&str, &str)]) -> Vec<Arc<Frame>> {
    let mut p = Params { tff: Some(true), interlaced: true, ..Params::default() };
    given.iter().for_each(|(key, value)| p.set(key, value).unwrap());
    let input = Clip::from_shared(FILM, (25, 1), film.to_vec());
    let out = chain(&input, &Inject::default(), &mut Graph::new(resolve(&p).unwrap())).unwrap();
    (0..out.len()).map(|n| out.get(n)).collect()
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
    /// Les instants que le greffon a promis de ne pas dépasser.
    promised: Mutex<(f64, f64)>,
    /// La mémoire de l'image à rendre.
    out: Box<Shown>,
    lent: AtomicUsize,
    complaint: Mutex<Option<String>>,
}

struct Named {
    editor: *const Editor,
    name: String,
    set: Set,
}

/// Une image de l'hôte : ses propriétés, et ses pixels, de bas en haut.
struct Shown {
    editor: *const Editor,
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
                let editor = &*(*shown).editor;
                assert!(editor.lent.fetch_sub(1, Ordering::SeqCst) > 0, "une image rendue deux fois");
                if !std::ptr::eq(shown, &raw const *editor.out) {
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
        editor.out.set.handle()
    } else {
        let (from, until) = *editor.promised.lock().unwrap();
        assert!((from..=until).contains(&time), "instant {time}, hors de {from}..{until}");
        let Some(shown) = editor.show(time) else { return FAILED };
        unsafe { (*Box::into_raw(shown)).set.handle() }
    };
    editor.lent.fetch_add(1, Ordering::SeqCst);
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
        let out = Box::new(Shown { editor: null(), set: Set::default(), pixels: vec![7.0; 96 * 64 * 4] });
        let mut editor = Box::new(Editor {
            bytes,
            film: Mutex::new(film),
            cut,
            twice,
            first,
            last,
            effect: Set::default(),
            named: Mutex::default(),
            promised: Mutex::default(),
            out,
            lent: AtomicUsize::new(0),
            complaint: Mutex::default(),
        });
        let address = &raw const *editor;
        editor.out.editor = address;
        editor.out.dress(bytes);

        static HOST: Mutex<Option<usize>> = Mutex::new(None);
        let host = *HOST.lock().unwrap().get_or_insert_with(|| {
            let props = Set::default().with("OfxImageEffectPropTemporalClipAccess", [Value::Int(1)]);
            let host = Host { props: Box::leak(Box::new(props)).handle(), fetch_suite };
            Box::into_raw(Box::new(host)) as usize
        });
        assert_eq!(OfxGetNumberOfPlugins(), 1);
        assert!(OfxGetPlugin(1).is_null());
        unsafe { ((*OfxGetPlugin(0)).set_host)(host as *mut Host) };
        let (none, effect) = (Set::default(), address.cast_mut().cast());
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

    fn matrix(&self) -> Matrix {
        Matrix::new(false, self.bytes)
    }

    /// Ce que montre le clip à cet instant : de bas en haut, et en couleurs.
    fn show(&self, time: f64) -> Option<Box<Shown>> {
        let film = self.film.lock().unwrap();
        let frame = film.get((time as usize + self.cut) / self.twice)?;
        let mut shown = Box::new(Shown { editor: self, set: Set::default(), pixels: vec![0.25; 96 * 64 * 4] });
        for y in 0..64 {
            let rows = [0, 1, 2].map(|i| frame.planes[i].row(63 - y));
            let row = 96 * 4 * y..96 * 4 * (y + 1);
            if self.bytes {
                self.matrix().write_row::<u8, 4>(rows, &mut bytes_of(&mut shown.pixels)[row]);
            } else {
                self.matrix().write_row::<f32, 4>(rows, &mut shown.pixels[row]);
            }
        }
        shown.dress(self.bytes);
        Some(shown)
    }

    /// Demande une image, comme un vrai : d'abord ce qu'il faudra, puis l'image.
    fn render(&self, time: usize) -> Result<Frame, String> {
        let args = Set::default().with("OfxPropTime", [Value::Double(time as f64)]);
        let args = args.with("OfxImageEffectPropRenderScale", [Value::Double(1.0), Value::Double(1.0)]);
        let needed = Set::default();
        let answer = act(c"OfxImageEffectActionGetFramesNeeded", self.handle(), &args, &needed);
        *self.promised.lock().unwrap() = match answer {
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
        let status = act(c"OfxImageEffectActionRender", self.handle(), &args, &Set::default());
        assert_eq!(self.lent.load(Ordering::SeqCst), 0, "des images ne sont pas rendues");
        match self.complaint.lock().unwrap().clone() {
            Some(why) => {
                assert_eq!(status, FAILED);
                return Err(why);
            }
            None => assert_eq!(status, OK, "un échec sans un mot"),
        }
        let mut planes = [0; 3].map(|_| vec![0; 96 * 64]);
        let mut pixels = self.out.pixels.clone();
        for y in 0..64 {
            let row = 96 * 4 * (63 - y)..96 * 4 * (64 - y);
            let [a, b, c] = &mut planes;
            let to = [a, b, c].map(|plane| &mut plane[96 * y..96 * (y + 1)]);
            if self.bytes {
                self.matrix().read_row::<u8, 4>(&bytes_of(&mut pixels)[row], to);
            } else {
                let mut alphas = pixels[row.clone()].iter().skip(3).step_by(4);
                assert!(alphas.all(|&alpha| alpha == 0.25), "l'opacité a changé");
                self.matrix().read_row::<f32, 4>(&pixels[row], to);
            }
        }
        Ok(Frame { planes: planes.into_iter().map(|plane| Plane::from_vec(96, 64, plane)).collect() })
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let none = Set::default();
        assert_eq!(act(c"OfxActionDestroyInstance", self.handle(), &none, &none), OK);
    }
}

impl Shown {
    fn dress(&mut self, bytes: bool) {
        let (depth, size) = if bytes { (c"OfxBitDepthByte", 1) } else { (c"OfxBitDepthFloat", 4) };
        let itself = Value::Pointer((&raw mut *self).cast());
        self.set = Set::default()
            .with("shown", [itself])
            .with("OfxImagePropData", [Value::Pointer(self.pixels.as_mut_ptr().cast())])
            .with("OfxImagePropBounds", [0, 0, 96, 64].map(Value::Int))
            .with("OfxImagePropRowBytes", [Value::Int(96 * 4 * size)])
            .with("OfxImageEffectPropPixelDepth", [Value::Text(depth.into())])
            .with("OfxImageEffectPropComponents", [Value::Text(c"OfxImageComponentRGBA".into())]);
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

/// Un hôte sur huit bits, l'autre ordre des trames, et des réglages écrits à la main.
#[test]
fn the_settings_are_obeyed() {
    let film = film(10, 0);
    let editor = Editor::new(film.clone(), 2, 0, true);
    editor.choose("fieldOrder", Value::Int(2));
    editor.choose("settings", Value::Text(c"TR2=3 Sharpness=0.5".into()));
    // Ce que l'hôte montre sur huit bits n'est pas tout à fait le film : on part de ce qu'il montre.
    let matrix = Matrix::new(false, true);
    let shown = |frame: &Arc<Frame>| {
        let mut planes = [0; 3].map(|_| vec![0; 96 * 64]);
        for y in 0..64 {
            let mut row = [0u8; 96 * 4];
            matrix.write_row::<u8, 4>([0, 1, 2].map(|i| frame.planes[i].row(y)), &mut row);
            let [a, b, c] = &mut planes;
            matrix.read_row::<u8, 4>(&row, [a, b, c].map(|plane| &mut plane[96 * y..96 * (y + 1)]));
        }
        Arc::new(Frame { planes: planes.into_iter().map(|plane| Plane::from_vec(96, 64, plane)).collect() })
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
