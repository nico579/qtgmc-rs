//! Un faux VirtualDub, pour essayer la porte sans ouvrir le vrai.
//!
//! Il pose le filtre sur un petit film, l'appelle dans le même ordre que lui, et compare ce qu'il en reçoit aux images
//! du programme. Il est aussi strict : il ne donne que les images demandées, et trente-deux au plus à la fois.

use super::*;
use crate::sample::{deepened, film, whole};
use std::cell::RefCell;
use std::mem::{transmute, zeroed};

const W: usize = 96;
const H: usize = 64;
/// Des formats que nous ne lisons pas : du rouge, du vert et du bleu, du 4:2:2 où tout se suit (YUY2, v210), les images
/// faites d'une seule trame, et celui que VirtualDub invente pour nous mettre à l'épreuve.
const REFUSED: [i32; 7] = [7, 8, 11, 21, 49, 56, 255];

/// Le filtre, tel que VirtualDub2 le reçoit en ouvrant le greffon.
fn definition() -> &'static Definition {
    unsafe extern "C" fn add(
        module: *mut c_void,
        definition: *const Definition,
        size: c_int,
        modern: *const ModernDefinition,
        modern_size: c_int,
    ) -> *mut c_void {
        let sizes = (size as usize, modern_size as usize);
        if sizes == (size_of::<Definition>(), size_of::<ModernDefinition>()) && !modern.is_null() {
            // SAFETY : l'adresse que nous avons donnée nous-mêmes, plus bas.
            unsafe { module.cast::<*const Definition>().write(definition) };
        }
        null_mut()
    }
    let mut found: *const Definition = null();
    let (mut versions, functions) = ([0; 4], ModernFunctions { add_filter: add });
    let [version, oldest, modern, modern_oldest] = &mut versions;
    unsafe {
        let module = (&raw mut found).cast();
        assert_eq!(FilterModModuleInit(module, &functions, version, oldest, modern, modern_oldest), 0);
        assert_eq!(versions, [VERSION, OLDEST, MODERN_VERSION, MODERN_OLDEST]);
        assert!(versions[1] <= 15, "VirtualDub 1.9.11 s'arrête à la version 15 de l'interface");
        found.as_ref().expect("le greffon n'a pas donné de filtre")
    }
}

/// Une image dans la mémoire de VirtualDub. Son deuxième plan est rangé de bas en haut, comme il y en a.
struct Picture {
    memory: Vec<Vec<u8>>,
    format: Format,
    pixmap: Pixmap,
    bitmap: Bitmap,
}

impl Picture {
    fn new(format: Format, number: usize) -> Box<Picture> {
        // SAFETY : des nombres et des adresses, pour qui zéro est une valeur comme une autre.
        let (pixmap, bitmap) = unsafe { zeroed::<(Pixmap, Bitmap)>() };
        let mut picture = Box::new(Picture { memory: Vec::new(), format, pixmap, bitmap });
        let mut places = [(null_mut(), 0); 3];
        for i in 0..format.planes {
            let (w, h) = format.plane_dims(i);
            let pitch = w * format.depth.bytes() + 14;
            picture.memory.push(vec![0; pitch * h]);
            let first = picture.memory[i].as_mut_ptr();
            places[i] = if i == 1 {
                (first.wrapping_add(pitch * (h - 1)), -(pitch as isize))
            } else {
                (first, pitch as isize)
            };
        }
        let pixmap = &mut picture.pixmap;
        (pixmap.w, pixmap.h) = (format.w as i32, format.h as i32);
        [(pixmap.data, pixmap.pitch), (pixmap.data2, pixmap.pitch2), (pixmap.data3, pixmap.pitch3)] = places;
        picture.bitmap.number = number as i64;
        picture.bitmap.pixmap = &picture.pixmap;
        picture
    }

    fn places(&self) -> Vec<(*mut u8, isize)> {
        planes_of(&self.pixmap, self.format).unwrap()
    }

    fn of<P: Pixel>(format: Format, number: usize, frame: &Frame<P>) -> Box<Picture> {
        let picture = Picture::new(format, number);
        for (plane, (data, pitch)) in frame.planes.iter().zip(picture.places()) {
            unsafe { copy_out(plane, data, pitch) };
        }
        picture
    }

    fn frame<P: Pixel>(&self) -> Frame<P> {
        unsafe { read(&self.pixmap, self.format).unwrap() }
    }
}

/// Ce que le filtre demande avant de rendre une image.
#[repr(C)]
struct Asked {
    prefetcher: Prefetcher,
    frames: Vec<i64>,
    origin: i64,
}

static ASKED: PrefetcherTable = {
    unsafe extern "system" fn frame(asked: *mut Prefetcher, source: i32, n: i64, _: u64) {
        unsafe { (*asked.cast::<Asked>()).frames.push(if source == 0 { n } else { -1 }) };
    }
    unsafe extern "system" fn origin(asked: *mut Prefetcher, source: i32, n: i64) {
        unsafe { (*asked.cast::<Asked>()).origin = if source == 0 { n } else { -1 } };
    }
    PrefetcherTable { others: [null(); 3], frame, direct: null(), origin }
};
// SAFETY : cette table ne change jamais.
unsafe impl Sync for PrefetcherTable {}

/// Ce que VirtualDub2 sait des images de plus de 8 bits.
#[repr(C)]
struct Reader {
    reader: PixmapReader,
    info: PixmapInfo,
}

static READER: PixmapReaderTable = {
    method! {
        fn info(reader: *mut PixmapReader, pixmap: *const Pixmap) -> *const PixmapInfo {
            if pixmap.is_null() { null() } else { unsafe { &(*reader.cast::<Reader>()).info } }
        }
    }
    PixmapReaderTable { info }
};

thread_local! {
    /// Ce dont le filtre s'est plaint.
    static COMPLAINT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Prend la plainte, et rend la main : le vrai lancerait ici son exception.
unsafe extern "C-unwind" fn complain(format: *const c_char, text: *const c_char) {
    let text = unsafe { (CStr::from_ptr(format), CStr::from_ptr(text)) };
    assert_eq!(text.0, c"%s");
    COMPLAINT.set(Some(text.1.to_string_lossy().into_owned()));
}

/// Un filtre posé sur une vidéo.
struct Dub {
    definition: &'static Definition,
    functions: Functions,
    /// Les octets que VirtualDub garde au filtre.
    data: Box<*const c_void>,
}

impl Dub {
    fn new(settings: &str) -> Dub {
        let definition = definition();
        assert_eq!(definition.instance_size as usize, size_of::<*const c_void>());
        unsafe extern "C" fn add(_: *mut c_void, _: *const Definition, _: c_int) -> *mut c_void {
            null_mut()
        }
        // SAFETY : sous Windows, une fonction du C reçoit deux adresses de la même façon, que leur nombre soit fixé
        // d'avance ou non.
        let except = unsafe {
            transmute::<unsafe extern "C-unwind" fn(*const c_char, *const c_char), unsafe extern "C-unwind" fn(_, ...)>(
                complain,
            )
        };
        let functions = Functions { add_filter: add, others: [null(); 5], except };
        let dub = Dub { definition, functions, data: Box::new(null()) };
        assert_eq!(dub.act(|fa, ff| unsafe { definition.init.unwrap()(fa, ff) }), 0);
        dub.configure(settings);
        dub
    }

    /// Appelle le filtre, sans image.
    fn act<T>(&self, call: impl FnOnce(*mut Activation, *const Functions) -> T) -> T {
        // SAFETY : des nombres et des adresses.
        let mut fa: Activation = unsafe { zeroed() };
        fa.definition = self.definition;
        fa.data = (&raw const *self.data).cast_mut().cast();
        call(&mut fa, &self.functions)
    }

    /// Ce que ferait la ligne `Config("…")` d'un script.
    fn configure(&self, settings: &str) {
        // SAFETY : la liste que le filtre vient de donner, close par une ligne vide.
        let function = unsafe {
            let functions = (*self.definition.script).functions;
            assert!((*functions.add(1)).name.is_null());
            &*functions
        };
        let name = unsafe { (CStr::from_ptr(function.name), CStr::from_ptr(function.arguments)) };
        assert_eq!(name, (c"Config", c"0s"));
        let text = CString::new(settings).unwrap();
        let text = text.as_ptr();
        let value = ScriptValue { kind: 0, object: null(), text: &text };
        self.act(|fa, _| unsafe { function.call.unwrap()(null_mut(), fa, &value, 1) });
    }

    /// Ce que le filtre écrit : dans un script, et dans la liste.
    fn texts(&self) -> [String; 2] {
        let mut room = [[0; 200]; 2];
        let [script, list] = &mut room;
        self.act(|fa, ff| unsafe {
            assert!(self.definition.script_text.unwrap()(fa, ff, script.as_mut_ptr(), 200));
            self.definition.text.unwrap()(fa, ff, list.as_mut_ptr(), 200);
        });
        room.map(|text| unsafe { CStr::from_ptr(text.as_ptr()) }.to_str().unwrap().to_string())
    }

    /// Propose un format : ce que répond le filtre, le format de ce qu'il rendra, sa cadence, et combien d'images.
    fn offer(&self, format: i32, count: i64) -> (c_long, i32, [u32; 2], i64) {
        // SAFETY : des nombres et des adresses.
        let mut layouts: [Layout; 2] = unsafe { zeroed() };
        // Comme le fait la 1.9.11 : l'image à rendre est d'abord rangée comme la source. Les suivantes mettent 0.
        for layout in &mut layouts {
            (layout.w, layout.h, layout.format, layout.pitch) = (W as i32, H as i32, format, 128);
        }
        let mut bitmaps = layouts.each_mut().map(|layout| {
            let mut bitmap: Bitmap = unsafe { zeroed() };
            (bitmap.rate, bitmap.count, bitmap.layout) = ([25, 1], count, layout);
            bitmap
        });
        let [src, dst] = &mut bitmaps;
        let answer = self.act(|fa, ff| unsafe {
            ((*fa).src, (*fa).dst) = (src, dst);
            self.definition.param.unwrap()(fa, ff)
        });
        let pitch = if answer < 0 { 128 } else { 0 };
        assert_eq!((layouts[1].w, layouts[1].h, layouts[1].pitch), (W as i32, H as i32, pitch));
        (answer, layouts[1].format, bitmaps[1].rate, bitmaps[1].count)
    }

    fn start(&self) -> Result<(), String> {
        self.act(|fa, ff| unsafe { self.definition.start.unwrap()(fa, ff) });
        COMPLAINT.take().map_or(Ok(()), Err)
    }

    fn end(&self) {
        self.act(|fa, ff| unsafe { self.definition.end.unwrap()(fa, ff) });
    }

    /// Fait rendre l'image `n`, comme lui : il demande au filtre ce qu'il lui faut, le réunit, puis l'appelle.
    fn image<P: Pixel>(&self, format: Format, film: &[Arc<Frame<P>>], n: usize) -> Result<Frame<P>, String> {
        let prefetcher = Prefetcher { table: &ASKED };
        let mut asked = Asked { prefetcher, frames: Vec::new(), origin: -1 };
        let object = (&raw mut asked).cast();
        assert!(self.act(|fa, ff| unsafe { self.definition.prefetch.unwrap()(fa, ff, n as i64, object) }));
        // La première est celle dont vient l'image, et l'on n'en demande aucune deux fois.
        assert_eq!(asked.frames[0], asked.origin);
        assert!(asked.frames.len() <= MOST && asked.frames.iter().all(|&n| (0..film.len() as i64).contains(&n)));
        assert!(asked.frames.iter().enumerate().all(|(i, n)| !asked.frames[..i].contains(n)));

        let given: Vec<_> = asked.frames.iter().map(|&n| Picture::of(format, n as usize, &*film[n as usize])).collect();
        let sources: Vec<*const Bitmap> = given.iter().map(|picture| &raw const picture.bitmap).collect();
        let mut out = Picture::new(format, n);
        let table = &raw const READER;
        let white = match format.depth.bits() {
            8 => 0,
            10 => 1020,
            _ => format.depth.peak() as u32,
        };
        let mut reader = Reader { reader: PixmapReader { table }, info: PixmapInfo { white: [white; 4] } };
        // SAFETY : des nombres et des adresses.
        let mut modern: ModernActivation = unsafe { zeroed() };
        modern.reader = (&raw mut reader).cast();
        self.act(|fa, ff| unsafe {
            (*fa).src = sources[0].cast_mut();
            (*fa).dst = &mut out.bitmap;
            ((*fa).sources, (*fa).source_count) = (sources.as_ptr(), sources.len() as u32);
            (*fa).modern = &modern;
            self.definition.run.unwrap()(fa, ff)
        });
        COMPLAINT.take().map_or_else(|| Ok(out.frame()), Err)
    }

    /// Une copie, comme en fait VirtualDub quand il ouvre son dialogue ou lance une tâche.
    fn copy(&self) -> Dub {
        let copy = Dub { data: Box::new(null()), functions: Functions { ..self.functions }, ..*self };
        let to = (&raw const *copy.data).cast_mut().cast();
        self.act(|fa, ff| unsafe { self.definition.copy.unwrap()(fa, ff, to, fa, ff) });
        copy
    }
}

impl Drop for Dub {
    fn drop(&mut self) {
        // Deux fois : VirtualDub le fait quand un filtre s'installe mal.
        for _ in 0..2 {
            self.act(|fa, ff| unsafe { self.definition.deinit.unwrap()(fa, ff) });
        }
        assert!(self.data.is_null());
    }
}

fn format(ssx: u32, ssy: u32, planes: usize, bits: u32) -> Format {
    Format { w: W, h: H, ssx, ssy, planes, depth: Depth::new(bits).unwrap() }
}

/// Le filtre rend les images du programme, au bit près, dans tous les formats qu'il accepte.
#[test]
fn virtualdub_gets_the_images_of_the_program() {
    let formats = [
        (9, 9, format(0, 0, 1, 8)),
        (13, 13, format(0, 0, 3, 8)),
        (41, 41, format(1, 0, 3, 8)),
        (28, 28, format(1, 1, 3, 8)),
        // La chroma entre entrelacée, et ressort sans l'être.
        (45, 15, format(1, 1, 3, 8)),
        (48, 42, format(1, 1, 3, 8)),
        (59, 59, format(1, 0, 3, 10)),
        (60, 60, format(1, 1, 3, 12)),
        (58, 58, format(0, 0, 3, 16)),
    ];
    let dub = Dub::new("Preset=Faster");
    for (given, returned, format) in formats {
        let film = film(format, 11, 0);
        assert_eq!(dub.offer(given, 11), (5, returned, [50, 1], 22), "format {given}");
        dub.start().unwrap();
        if format.depth == Depth::EIGHT {
            for (n, expected) in whole(format, &film, &[("Preset", "Faster")]).iter().enumerate() {
                assert_eq!(dub.image(format, &film, n).unwrap(), **expected, "format {given}, image {n}");
            }
        } else {
            let film: Vec<_> = film.iter().map(|frame| deepened(frame, format.depth)).collect();
            for (n, expected) in whole(format, &film, &[("Preset", "Faster")]).iter().enumerate() {
                assert_eq!(dub.image(format, &film, n).unwrap(), **expected, "format {given}, image {n}");
            }
        }
        dub.end();
    }
}

/// Les réglages du dialogue sont ceux du programme, et l'on peut sauter d'une image à l'autre.
#[test]
fn settings_reach_the_chain_and_frames_come_in_any_order() {
    let format = format(1, 0, 3, 8);
    let film = film(format, 14, 0);
    let dub = Dub::new("TFF=False FPSDivisor=2 TR2=3 Sharpness=0.5");
    assert_eq!(dub.offer(14, 14), (5, 14, [25, 1], 14));
    dub.start().unwrap();
    let expected = whole(format, &film, &[("TFF", "False"), ("FPSDivisor", "2"), ("TR2", "3"), ("Sharpness", "0.5")]);
    for n in [5, 6, 7, 2, 13, 0, 1] {
        assert_eq!(dub.image(format, &film, n).unwrap(), *expected[n], "image {n}");
    }
}

/// On change la vidéo en amont, sans que VirtualDub s'arrête : ce qu'on avait d'elle ne vaut plus.
#[test]
fn a_change_upstream_is_seen_at_once() {
    let format = format(1, 1, 3, 8);
    let (dark, light) = (film(format, 12, 0), film(format, 12, 30));
    let dub = Dub::new("Preset=Faster");
    dub.offer(15, 12);
    dub.start().unwrap();
    let expected = [&dark, &light].map(|film| whole(format, film, &[("Preset", "Faster")]));
    assert_eq!(dub.image(format, &dark, 9).unwrap(), *expected[0][9]);
    dub.act(|fa, ff| unsafe { dub.definition.event.unwrap()(fa, ff, 1, null()) });
    assert_eq!(dub.image(format, &light, 10).unwrap(), *expected[1][10]);
}

#[test]
fn other_formats_are_refused_and_an_unknown_length_stays_so() {
    let dub = Dub::new("");
    for format in REFUSED {
        assert_eq!(dub.offer(format, 10).0, -1, "format {format}");
    }
    assert_eq!(dub.offer(14, -1), (5, 14, [50, 1], -1));
}

/// Un script garde tous les réglages, et les retrouve.
#[test]
fn a_script_carries_the_settings() {
    let dub = Dub::new("");
    assert_eq!(dub.texts(), ["Config(\"Preset=Slower TFF=True\")", " (Slower, TFF)"]);
    dub.configure("tr2=3 opencl=true Preset=\"very slow\" FPSDivisor=2 tff=0 TFF=false NoisePreset=\"Very Fast\"");
    let [script, list] = dub.texts();
    let settings = "Preset=\\\"Very Slow\\\" TFF=False FPSDivisor=2 opencl=True tr2=3 tff=0 NoisePreset=\\\"Very Fast\\\"";
    assert_eq!(script, format!("Config(\"{settings}\")"));
    assert_eq!(list, " (Very Slow, BFF, same frame rate, OpenCL, tr2=3 tff=0 NoisePreset=\"Very Fast\")");
    let copy = Dub::new(&settings.replace('\\', ""));
    assert_eq!(copy.texts(), [script, list]);

    // Trop long pour la place qu'il a, le texte est coupé, et VirtualDub le sait.
    let mut room = [1; 12];
    let whole = dub.act(|fa, ff| unsafe { dub.definition.script_text.unwrap()(fa, ff, room.as_mut_ptr(), 12) });
    assert!(!whole);
    assert_eq!(unsafe { CStr::from_ptr(room.as_ptr()) }, c"Config(\"Pre");
}

/// VirtualDub copie ses filtres. Chaque copie part des mêmes réglages, et vit sa vie.
#[test]
fn a_copy_goes_its_own_way() {
    let dub = Dub::new("Preset=Fast");
    let copy = dub.copy();
    assert_eq!(copy.texts(), dub.texts());
    copy.configure("Preset=Draft");
    assert_eq!([dub.texts()[1].as_str(), copy.texts()[1].as_str()], [" (Fast, TFF)", " (Draft, TFF)"]);
    drop(dub);
    assert_eq!(copy.offer(14, 5).0, 5);
}

/// Un réglage qui n'a pas de sens n'empêche pas de poser le filtre : on le dit quand la vidéo part, et on le corrige.
#[test]
fn a_wrong_setting_is_told_at_the_start() {
    let dub = Dub::new("TR2=many");
    assert_eq!(dub.start(), Err("QTGMC: the format of the video is unknown".into()));
    assert_eq!(dub.offer(14, 10), (5, 14, [25, 1], 10));
    let complaint = dub.start().unwrap_err();
    assert!(complaint.starts_with("QTGMC: ") && complaint.contains("many"), "{complaint}");
    let (format, given) = (format(1, 0, 3, 8), film(format(1, 0, 3, 8), 10, 0));
    dub.configure("TR2=1 Preset=Draft");
    assert_eq!(dub.offer(14, 10), (5, 14, [50, 1], 20));
    dub.start().unwrap();
    dub.image(format, &given, 3).unwrap();

    // Une image qui n'a pas la bonne taille est une erreur, et non un accident.
    let small = Format { w: 48, ..format };
    let complaint = dub.image(small, &film(small, 10, 0), 9).unwrap_err();
    assert_eq!(complaint, "QTGMC: a frame is not the size of the clip");
}
