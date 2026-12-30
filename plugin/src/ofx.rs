//! La porte des logiciels de montage et d'effets : OpenFX.
//!
//! L'hôte ouvre la bibliothèque, y trouve [`OfxGetPlugin`], et n'appelle plus ensuite qu'une fonction, `main_entry`,
//! avec le nom de ce qu'il veut : une action. Le greffon se décrit, dit ses réglages, puis rend une image par instant
//! du montage. Voici ce qui lui est propre :
//!
//! - `timing` : le montage n'a pas la cadence de la vidéo ;
//! - `image` : l'hôte range ses images de bas en haut ;
//! - `colour` : et il les veut en rouge, vert et bleu.
//!
//! Reste une difficulté : on peut changer quelque chose en amont, l'étalonnage par exemple, sans que l'hôte nous en
//! prévienne. Or nous gardons en mémoire ce que nous avons calculé des images d'avant. On compare donc ce que l'hôte
//! montre à présent à ce qu'il avait montré, et l'on repart de zéro si cela a changé.

mod api;
mod chains;
mod colour;
mod image;
#[cfg(test)]
mod tests;
mod timing;

use api::{
    EffectSuite, FAILED, Handle, Host, MISSING_HOST_FEATURE, MessageSuite, OK, ParameterSuite, Plugin, PropertySuite,
    Props, REPLY_DEFAULT, Status,
};
use chains::{Chain, Purpose, Registry};
use colour::Matrix;
use image::{FORMAT, Image, Layout};
use qtgmc::clip::Format;
use qtgmc::hosted;
use qtgmc::pixel::{Depth, Pixel};
use qtgmc::plane::Frame;
use qtgmc::qtgmc::Params;
use std::collections::{HashSet, VecDeque};
use std::ffi::{CStr, c_char, c_int};
use std::hash::Hash;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use timing::{Timing, Told};

static PLUGIN: Plugin = Plugin {
    api: c"OfxImageEffectPluginAPI".as_ptr(),
    api_version: 1,
    identifier: c"io.github.nico579.qtgmc".as_ptr(),
    // Un montage enregistré retient le premier de ces nombres : il ne changera que si ses réglages perdent leur sens.
    major: 1,
    minor: 0,
    set_host,
    main_entry,
};

#[unsafe(no_mangle)]
pub extern "C" fn OfxGetNumberOfPlugins() -> c_int {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn OfxGetPlugin(n: c_int) -> *const Plugin {
    if n == 0 { &PLUGIN } else { null() }
}

/// Un menu.
struct Menu {
    name: &'static CStr,
    label: &'static CStr,
    hint: &'static CStr,
    choices: &'static [&'static CStr],
    default: c_int,
}

const MENUS: [Menu; 5] = [
    Menu {
        name: c"preset",
        label: c"Preset",
        hint: c"How much care to take. Slower is QTGMC's own choice; Faster is about three times as fast.",
        choices: &crate::PRESETS,
        default: 2,
    },
    Menu {
        name: c"fieldOrder",
        label: c"Field order",
        hint: c"Which field was shot first. If motion jerks back and forth, choose the other one. \
                Automatic follows the editor, and takes the top field when it says nothing.",
        choices: &[c"Automatic", c"Top field first", c"Bottom field first"],
        default: 0,
    },
    Menu {
        name: c"frameRate",
        label: c"Images",
        hint: c"One image per field gives the smoothest motion, but the timeline must run at twice the frame rate of \
                the video: 50 for 25, 59.94 for 29.97. Automatic looks at the timeline. In Natron, One per field \
                doubles the frame rate by itself.",
        choices: &[c"Automatic", c"One per field", c"One per frame"],
        default: 0,
    },
    Menu {
        name: c"matrix",
        label: c"Colour matrix",
        hint: c"How the video was coded. Automatic takes Rec. 709 above 576 lines, and Rec. 601 below.",
        choices: &[c"Automatic", c"Rec. 601", c"Rec. 709"],
        default: 0,
    },
    Menu {
        name: c"light",
        label: c"Light",
        hint: c"Editors show the video's own values. Compositing programs, and some 32-bit projects, turn them into \
                linear light, where dark tones would be lost. Automatic knows that Natron and Nuke do.",
        choices: &[c"Automatic", c"As in the video", c"Linear"],
        default: 0,
    },
];
/// Leurs rangs.
const PRESET: usize = 0;
const FIELD_ORDER: usize = 1;
const FRAME_RATE: usize = 2;
const MATRIX: usize = 3;
const LIGHT: usize = 4;

const SETTINGS: &CStr = c"settings";
const DEEP: &CStr = c"sixteenBits";
const OPENCL: &CStr = c"opencl";
/// Où l'hôte garde pour nous ce qu'on attache à un effet.
const INSTANCE: &CStr = c"OfxPropInstanceData";

/// Les fonctions de l'hôte.
#[derive(Clone, Copy)]
struct Suites {
    property: &'static PropertySuite,
    effect: &'static EffectSuite,
    parameter: &'static ParameterSuite,
    message: Option<&'static MessageSuite>,
    /// D'ordinaire, cet hôte compte en lumière, et non en nombres de la vidéo.
    linear: bool,
    /// Il laisse un effet changer la cadence.
    sets_rate: bool,
}

/// L'hôte, qui se présente avant toute action.
static HOST: Mutex<Option<usize>> = Mutex::new(None);
static SUITES: Mutex<Option<Suites>> = Mutex::new(None);

/// Un fil qui a paniqué ne laisse rien ici à moitié fait.
fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

unsafe extern "C" fn set_host(host: *mut Host) {
    *lock(&HOST) = Some(host as usize);
}

unsafe extern "C" fn main_entry(action: *const c_char, effect: Handle, in_args: Handle, out_args: Handle) -> Status {
    let done = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY : l'hôte donne un nom d'action terminé par un zéro.
        let action = unsafe { CStr::from_ptr(action) };
        act(action, effect, in_args, out_args)
    }));
    done.unwrap_or(Err(FAILED)).unwrap_or_else(|status| status)
}

fn act(action: &CStr, effect: Handle, in_args: Handle, out_args: Handle) -> Result<Status, Status> {
    if action == c"OfxActionLoad" {
        return load();
    }
    let suites = (*lock(&SUITES)).ok_or(FAILED)?;
    let props = |set| Props { suite: suites.property, set };
    let instance = || Instance::of(&suites, effect);
    match action.to_bytes() {
        b"OfxActionDescribe" => describe(&suites, effect),
        b"OfxImageEffectActionDescribeInContext" => describe_in_context(&suites, effect),
        b"OfxActionCreateInstance" => Instance::create(suites, effect),
        b"OfxActionDestroyInstance" => Instance::destroy(&suites, effect),
        b"OfxImageEffectActionGetClipPreferences" => instance()?.clip_preferences(props(out_args)),
        b"OfxImageEffectActionGetTimeDomain" => instance()?.time_domain(props(out_args)),
        b"OfxImageEffectActionGetFramesNeeded" => instance()?.frames_needed(props(in_args), props(out_args)),
        b"OfxImageEffectActionIsIdentity" => instance()?.is_identity(props(in_args), props(out_args)),
        b"OfxImageEffectActionRender" => instance()?.render(props(in_args)),
        b"OfxActionPurgeCaches" => {
            let instance = instance()?;
            let mut state = lock(&instance.state);
            (state.eight, state.sixteen) = (None, None);
            drop(state);
            chains::purge();
            Ok(OK)
        }
        _ => Ok(REPLY_DEFAULT),
    }
}

fn load() -> Result<Status, Status> {
    let host = (*lock(&HOST)).ok_or(MISSING_HOST_FEATURE)? as *const Host;
    // SAFETY : l'hôte reste là tant qu'il nous appelle, et ses suites, une fois données, aussi. Chacune a la forme que
    // fixe la norme pour ce nom et cette version.
    unsafe {
        let host = &*host;
        let suite = |name: &CStr, version| (host.fetch_suite)(host.props, name.as_ptr(), version);
        let property = suite(c"OfxPropertySuite", 1).cast::<PropertySuite>().as_ref();
        let effect = suite(c"OfxImageEffectSuite", 1).cast::<EffectSuite>().as_ref();
        let parameter = suite(c"OfxParameterSuite", 1).cast::<ParameterSuite>().as_ref();
        let (Some(property), Some(effect), Some(parameter)) = (property, effect, parameter) else {
            return Err(MISSING_HOST_FEATURE);
        };
        // Sans accès aux images voisines, il n'y a pas de QTGMC.
        let abilities = Props { suite: property, set: host.props };
        if abilities.int(c"OfxImageEffectPropTemporalClipAccess", 0) == Some(0) {
            return Err(MISSING_HOST_FEATURE);
        }
        let message = suite(c"OfxMessageSuite", 2).cast::<MessageSuite>().as_ref();
        let name = abilities.text(c"OfxPropName").unwrap_or_default().to_lowercase();
        let linear = name.contains("natron") || name.contains("nuke");
        let sets_rate = abilities.int(c"OfxImageEffectPropSetableFrameRate", 0) == Some(1);
        *lock(&SUITES) = Some(Suites { property, effect, parameter, message, linear, sets_rate });
    }
    crate::stay_loaded();
    Ok(OK)
}

/// Une poignée, que l'hôte écrit à l'adresse qu'on lui donne.
fn handle(ask: impl FnOnce(*mut Handle) -> Status) -> Result<Handle, Status> {
    let mut found = null_mut();
    let status = ask(&mut found);
    if status == OK && !found.is_null() { Ok(found) } else { Err(FAILED) }
}

// SAFETY, pour toutes les fonctions qui suivent : les suites et les poignées viennent de l'hôte, qui les garde
// valables le temps de l'action.

fn props_of(suites: &Suites, effect: Handle) -> Result<Props<'static>, Status> {
    let set = handle(|to| unsafe { (suites.effect.get_property_set)(effect, to) })?;
    Ok(Props { suite: suites.property, set })
}

fn describe(suites: &Suites, effect: Handle) -> Result<Status, Status> {
    let props = props_of(suites, effect)?;
    props.set_text(c"OfxPropLabel", 0, c"QTGMC");
    props.set_text(c"OfxImageEffectPluginPropGrouping", 0, c"Deinterlace");
    let about = format!(
        "QTGMC {}, the motion-compensated deinterlacer: one full image per field.\nhttps://github.com/nico579/qtgmc-rs",
        qtgmc::VERSION
    );
    props.set_text(c"OfxPropPluginDescription", 0, &api::text(&about));
    for (i, context) in [c"OfxImageEffectContextFilter", c"OfxImageEffectContextGeneral"].into_iter().enumerate() {
        props.set_text(c"OfxImageEffectPropSupportedContexts", i as c_int, context);
    }
    for (i, depth) in [c"OfxBitDepthByte", c"OfxBitDepthShort", c"OfxBitDepthFloat"].into_iter().enumerate() {
        props.set_text(c"OfxImageEffectPropSupportedPixelDepths", i as c_int, depth);
    }
    props.set_int(c"OfxImageEffectPropTemporalClipAccess", 1);
    props.set_int(c"OfxImageEffectPropSupportsTiles", 0);
    props.set_int(c"OfxImageEffectPropSupportsMultiResolution", 1);
    // L'hôte peut nous appeler de plusieurs fils à la fois. À nous interdire ce luxe, il ferait autant de copies de
    // l'effet qu'il a de fils, et aucune ne verrait le film se dérouler. Dans l'ordre, tout de même, de préférence.
    props.set_text(c"OfxImageEffectPluginRenderThreadSafety", 0, c"OfxImageEffectRenderFullySafe");
    props.set_int(c"OfxImageEffectPluginPropHostFrameThreading", 0);
    // Dans un montage entrelacé, une seule fois par image : la nôtre n'a plus de trames.
    props.set_int(c"OfxImageEffectPluginPropFieldRenderTwiceAlways", 0);
    props.set_int(c"OfxImageEffectInstancePropSequentialRender", 2);
    Ok(OK)
}

fn describe_in_context(suites: &Suites, effect: Handle) -> Result<Status, Status> {
    for (name, temporal) in [(c"Source", 1), (c"Output", 0)] {
        let set = handle(|to| unsafe { (suites.effect.clip_define)(effect, name.as_ptr(), to) })?;
        let clip = Props { suite: suites.property, set };
        clip.set_text(c"OfxImageEffectPropSupportedComponents", 0, c"OfxImageComponentRGBA");
        clip.set_text(c"OfxImageEffectPropSupportedComponents", 1, c"OfxImageComponentRGB");
        clip.set_int(c"OfxImageEffectPropTemporalClipAccess", temporal);
        clip.set_int(c"OfxImageEffectPropSupportsTiles", 0);
        // L'image telle qu'elle est, ses deux trames entrelacées : d'ordinaire, l'hôte les séparerait lui-même.
        clip.set_text(c"OfxImageClipPropFieldExtraction", 0, c"OfxFieldBoth");
    }
    let params = handle(|to| unsafe { (suites.effect.get_param_set)(effect, to) })?;
    let define = |kind: &CStr, name: &CStr, label: &CStr, hint: &CStr| {
        let set = handle(|to| unsafe { (suites.parameter.define)(params, kind.as_ptr(), name.as_ptr(), to) })?;
        let param = Props { suite: suites.property, set };
        param.set_text(c"OfxPropLabel", 0, label);
        param.set_text(c"OfxParamPropHint", 0, hint);
        param.set_int(c"OfxParamPropAnimates", 0);
        Ok::<_, Status>(param)
    };
    for menu in &MENUS {
        let param = define(c"OfxParamTypeChoice", menu.name, menu.label, menu.hint)?;
        for (i, choice) in menu.choices.iter().enumerate() {
            param.set_text(c"OfxParamPropChoiceOption", i as c_int, choice);
        }
        param.set_int(c"OfxParamPropDefault", menu.default);
    }
    let hint = c"Any other setting of QTGMC, written as on the command line: TR2=3 Sharpness=0.8 EZDenoise=2";
    define(c"OfxParamTypeString", SETTINGS, c"More settings", hint)?.set_text(c"OfxParamPropDefault", 0, c"");
    let hint = c"Work on 16 bits per component instead of 8, for a video of 10 bits or more: none of its shades is \
                 lost. It takes twice the memory, and almost twice the time.";
    define(c"OfxParamTypeBoolean", DEEP, c"16 bits", hint)?.set_int(c"OfxParamPropDefault", 0);
    let hint = c"Let the graphics card do part of the work: the same images, sooner. It has no part in 16 bits.";
    define(c"OfxParamTypeBoolean", OPENCL, c"Use the graphics card", hint)?.set_int(c"OfxParamPropDefault", 0);
    Ok(OK)
}

fn is_full_size(in_args: Props) -> bool {
    (0..2).all(|i| in_args.double(c"OfxImageEffectPropRenderScale", i).is_none_or(|scale| scale == 1.0))
}

/// Un effet posé sur un clip du montage.
struct Instance {
    suites: Suites,
    effect: Handle,
    source: Handle,
    output: Handle,
    menus: [Handle; MENUS.len()],
    settings: Handle,
    deep: Handle,
    opencl: Handle,
    /// On ne le garde jamais pendant qu'on demande quelque chose à l'hôte. DaVinci Resolve prépare ses images dans un
    /// fil et les rend dans un autre : le second, qui nous tenait ce verrou, attendait une image du premier, et le
    /// premier attendait ce verrou pour nous parler de la suivante. L'export ne finissait jamais.
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// La chaîne dont on se sert, et ce qu'on sait du clip : sur huit bits, ou sur seize.
    eight: Option<Arc<Made<u8>>>,
    sixteen: Option<Arc<Made<u16>>>,
    /// La forme des images, dès qu'on en a vu une.
    layout: Option<Layout>,
    /// Quelle image montre l'hôte à quel instant, s'il est de ceux qui le disent.
    told: Option<Told>,
}

/// Jusqu'où il faut lire dans la source, et ce qui l'a décidé.
struct Reach {
    wish: Wish,
    per_field: bool,
    format: Format,
    before: usize,
    after: usize,
}

/// Les dernières mesures. On ne les refait pas pour chaque copie de l'effet : certaines ne durent qu'une image.
static REACHES: Mutex<VecDeque<Reach>> = Mutex::new(VecDeque::new());

/// Combien on en retient.
const REACHES_KEPT: usize = 16;

/// Les nombres dont on fait les images : un octet, ou deux. Tout ce qui suit ne s'écrit qu'une fois pour les deux ;
/// mais un `static` et un champ n'ont chacun qu'un type, et il en faut un pour chaque sorte.
trait Level: Pixel + Hash {
    const DEPTH: Depth;

    /// Les chaînes en service.
    fn registry() -> &'static Mutex<Registry<Self>>;

    /// Ce que cet effet a monté.
    fn made(state: &mut State) -> &mut Option<Arc<Made<Self>>>;
}

impl Level for u8 {
    const DEPTH: Depth = Depth::EIGHT;

    fn registry() -> &'static Mutex<Registry<u8>> {
        static REGISTRY: Mutex<Registry<u8>> = Mutex::new(Registry::new());
        &REGISTRY
    }

    fn made(state: &mut State) -> &mut Option<Arc<Made<u8>>> {
        &mut state.eight
    }
}

impl Level for u16 {
    const DEPTH: Depth = Depth::SIXTEEN;

    fn registry() -> &'static Mutex<Registry<u16>> {
        static REGISTRY: Mutex<Registry<u16>> = Mutex::new(Registry::new());
        &REGISTRY
    }

    fn made(state: &mut State) -> &mut Option<Arc<Made<u16>>> {
        &mut state.sixteen
    }
}

/// Ce que demande l'utilisateur.
#[derive(Clone, PartialEq)]
struct Wish {
    menus: [c_int; MENUS.len()],
    settings: String,
    /// Travailler sur seize bits.
    deep: bool,
    opencl: bool,
}

impl Wish {
    fn params(&self) -> Result<Params, String> {
        let mut p = Params { opencl: self.opencl, tff: Some(self.menus[FIELD_ORDER] != 2), ..Params::default() };
        let preset = MENUS[PRESET].choices.get(self.menus[PRESET] as usize).ok_or("unknown preset")?;
        p.set("Preset", &preset.to_string_lossy())?;
        crate::read_settings(&self.settings, &mut p)?;
        if p.fps_divisor != 1 {
            return Err("FPSDivisor: the menu Images decides how many images to make".into());
        }
        p.interlaced = p.input_type == 0;
        Ok(p)
    }

    /// Les mêmes, quand on veut une image par trame, ou une par image.
    fn params_for(&self, per_field: bool) -> Result<Params, String> {
        let p = self.params()?;
        Ok(Params { fps_divisor: if p.interlaced && !per_field { 2 } else { 1 }, ..p })
    }

    /// Le montage va-t-il au double de la source ? C'est ce qu'on demande, ou ce que laisse croire sa cadence.
    fn is_per_field(&self, rate: f64) -> bool {
        match self.menus[FRAME_RATE] {
            0 => rate >= timing::FAST,
            choice => choice == 1,
        }
    }
}

/// Ce que l'hôte dit du clip.
#[derive(Clone, Copy, PartialEq)]
struct Span {
    /// La cadence du montage.
    rate: f64,
    /// Les instants où le clip a des images. Si l'hôte n'en dit rien, il n'a pas de fin.
    range: (f64, f64),
    /// La trame du bas est la première.
    lower: bool,
}

/// Ce que montre l'hôte à un instant, et ce qu'on lui demande d'en faire.
struct Moment<P> {
    wish: Wish,
    span: Span,
    time: f64,
    layout: Layout,
    matrix: Matrix,
    now: Frame<P>,
    told: Option<Told>,
}

/// Ce qu'on sait du clip, et la chaîne dont on se sert. Plusieurs fils peuvent s'y fier en même temps.
struct Made<P: Level> {
    purpose: Purpose,
    span: Span,
    timing: Timing,
    /// A-t-on vu l'image changer, et donc où commence chacune ?
    sure: AtomicBool,
    /// La source est entrelacée : elle donne une image par trame, donc deux par image.
    interlaced: bool,
    chain: Weak<Chain<P>>,
    past: Mutex<Past>,
}

/// Ce qu'on a vu passer.
#[derive(Default)]
struct Past {
    /// Les images de la source qu'on a comparées à celles de la chaîne, et qu'on tient pour les bonnes.
    checked: HashSet<usize>,
    /// Les dernières images rendues.
    recent: VecDeque<usize>,
}

impl<P: Level> Made<P> {
    /// L'a-t-on monté pour ce que montre l'hôte, et pour ce qu'on demande d'en faire ?
    fn fits(&self, moment: &Moment<P>) -> bool {
        let Purpose { wish, layout, .. } = &self.purpose;
        (wish, *layout, self.span) == (&moment.wish, moment.layout, moment.span)
    }

    /// L'image de la source que montre cet instant, et le rang de celle qu'on en rend.
    fn position(&self, time: f64) -> (usize, usize) {
        let (image, field) = self.timing.position(time);
        (image, if self.interlaced && self.purpose.per_field { 2 * image + field } else { image })
    }
}

impl Past {
    /// Le film se déroule-t-il, si l'on en vient à l'image `n` ? Il faut qu'elle soit nouvelle, et proche des autres.
    fn unrolls(&mut self, n: usize) -> bool {
        let near = self.recent.back().is_some_and(|last| last.abs_diff(n) <= RECENT);
        let unrolls = near && !self.recent.contains(&n);
        self.recent.push_back(n);
        if self.recent.len() > RECENT {
            self.recent.pop_front();
        }
        unrolls
    }
}

/// Combien on en retient. C'est aussi de combien d'images un hôte à plusieurs fils peut les demander en désordre.
const RECENT: usize = 64;

/// Combien de chaînes on essaie pour une image, avant de renoncer.
const TRIES: usize = 8;

impl Instance {
    fn create(suites: Suites, effect: Handle) -> Result<Status, Status> {
        let clip = |name: &CStr| {
            handle(|to| unsafe { (suites.effect.clip_get_handle)(effect, name.as_ptr(), to, null_mut()) })
        };
        let params = handle(|to| unsafe { (suites.effect.get_param_set)(effect, to) })?;
        let param = |name: &CStr| {
            handle(|to| unsafe { (suites.parameter.get_handle)(params, name.as_ptr(), to, null_mut()) })
        };
        let mut menus = [null_mut(); MENUS.len()];
        for (menu, found) in MENUS.iter().zip(&mut menus) {
            *found = param(menu.name)?;
        }
        let instance = Instance {
            suites,
            effect,
            source: clip(c"Source")?,
            output: clip(c"Output")?,
            menus,
            settings: param(SETTINGS)?,
            deep: param(DEEP)?,
            opencl: param(OPENCL)?,
            state: Mutex::default(),
        };
        let props = props_of(&suites, effect)?;
        props.set_pointer(INSTANCE, Box::into_raw(Box::new(instance)).cast());
        props.set_int(c"OfxImageEffectInstancePropSequentialRender", 2);
        Ok(OK)
    }

    fn of(suites: &Suites, effect: Handle) -> Result<&'static Instance, Status> {
        let ours = props_of(suites, effect)?.pointer(INSTANCE).ok_or(FAILED)?;
        // SAFETY : c'est la boîte que `create` a confiée à cet effet, et `destroy` ne la reprend qu'après la dernière
        // action.
        Ok(unsafe { &*ours.cast::<Instance>() })
    }

    fn destroy(suites: &Suites, effect: Handle) -> Result<Status, Status> {
        let props = props_of(suites, effect)?;
        if let Some(ours) = props.pointer(INSTANCE) {
            props.set_pointer(INSTANCE, null_mut());
            // SAFETY : comme pour `of` ; plus personne ne s'en sert.
            let instance = unsafe { Box::from_raw(ours.cast::<Instance>()) };
            chains::leave(std::mem::take(&mut lock(&instance.state)));
        }
        Ok(OK)
    }

    fn wish(&self) -> Result<Wish, Status> {
        let int = |param: Handle| {
            let mut value: c_int = 0;
            let status = unsafe { (self.suites.parameter.get_value)(param, &raw mut value) };
            if status == OK { Ok(value) } else { Err(FAILED) }
        };
        let mut menus = [0; MENUS.len()];
        for (param, value) in self.menus.iter().zip(&mut menus) {
            *value = int(*param)?;
        }
        let mut text: *const c_char = null();
        let status = unsafe { (self.suites.parameter.get_value)(self.settings, &raw mut text) };
        let known = status == OK && !text.is_null();
        let settings = known.then(|| unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned());
        let (deep, opencl) = (int(self.deep)? != 0, int(self.opencl)? != 0);
        Ok(Wish { menus, settings: settings.unwrap_or_default(), deep, opencl })
    }

    fn source_props(&self) -> Result<Props<'_>, Status> {
        let set = handle(|to| unsafe { (self.suites.effect.clip_get_property_set)(self.source, to) })?;
        Ok(Props { suite: self.suites.property, set })
    }

    fn span(&self) -> Result<Span, Status> {
        let clip = self.source_props()?;
        let rate = clip.double(c"OfxImageEffectPropFrameRate", 0).filter(|rate| rate.is_finite());
        let range = |i| clip.double(c"OfxImageEffectPropFrameRange", i);
        let range = match (range(0), range(1)) {
            (Some(first), Some(last)) if last > first => (first, last),
            _ => (0.0, 1e9),
        };
        let lower = clip.text(c"OfxImageClipPropFieldOrder").as_deref() == Some("OfxFieldLower");
        Ok(Span { rate: rate.unwrap_or(0.0), range, lower })
    }

    /// Est-ce à nous de doubler la cadence ? Il faut qu'on le demande, et que l'hôte le permette.
    fn doubles(&self, wish: &Wish) -> bool {
        self.suites.sets_rate && wish.menus[FRAME_RATE] == 1 && wish.params().is_ok_and(|p| p.interlaced)
    }

    fn clip_preferences(&self, out_args: Props) -> Result<Status, Status> {
        // Un même instant de la source donne deux images différentes : l'hôte ne doit pas réemployer la première.
        out_args.set_int(c"OfxImageEffectFrameVarying", 1);
        out_args.set_text(c"OfxImageClipPropFieldOrder", 0, c"OfxFieldNone");
        if self.doubles(&self.wish()?) {
            out_args.set_double(c"OfxImageEffectPropFrameRate", 0, 2.0 * self.span()?.rate);
        }
        Ok(OK)
    }

    /// De quand à quand l'effet a des images. S'il ne change pas la cadence, l'hôte le sait sans nous.
    fn time_domain(&self, out_args: Props) -> Result<Status, Status> {
        if !self.doubles(&self.wish()?) {
            return Ok(REPLY_DEFAULT);
        }
        let (first, last) = self.span()?.range;
        out_args.set_double(c"OfxImageEffectPropFrameRange", 0, first);
        out_args.set_double(c"OfxImageEffectPropFrameRange", 1, first + 2.0 * (last - first) + 1.0);
        Ok(OK)
    }

    /// À quel instant de la source correspond celui qu'on rend : le même, sauf si nous doublons la cadence.
    fn source_time(&self, time: f64) -> Result<f64, Status> {
        if !self.doubles(&self.wish()?) {
            return Ok(time);
        }
        let timing = Timing::doubled(self.span()?.range.0);
        Ok(timing.time_of(timing.position(time).0, time))
    }

    /// Quand l'hôte montre l'image en petit pour aller plus vite, ses lignes ne sont plus celles des trames : il n'y a
    /// rien à désentrelacer, et il peut prendre la source telle quelle.
    fn is_identity(&self, in_args: Props, out_args: Props) -> Result<Status, Status> {
        if is_full_size(in_args) {
            return Ok(REPLY_DEFAULT);
        }
        let time = self.source_time(in_args.double(c"OfxPropTime", 0).ok_or(FAILED)?)?;
        out_args.set_text(c"OfxPropName", 0, c"Source");
        out_args.set_double(c"OfxPropTime", 0, time);
        Ok(OK)
    }

    /// Retient quelle image montre l'hôte à l'instant `time`, s'il le dit, et rend tout ce qu'il a dit jusqu'ici.
    fn listen(&self, in_args: Props, time: f64) -> Option<Told> {
        let image = in_args.int(c"OfxImageEffectPropSrcFrame", 0);
        let mut state = lock(&self.state);
        if let Some(image) = image {
            state.told = Some(Told::hear(state.told, time, image.into()));
        }
        state.told
    }

    /// Les instants dont on aura besoin pour rendre celui-ci. Les réglages et la taille des images disent combien il en
    /// faut de la source ; dans un montage rapide, chacune prend deux instants, sauf chez un hôte qui compte en images.
    fn frames_needed(&self, in_args: Props, out_args: Props) -> Result<Status, Status> {
        const RANGE: &CStr = c"OfxImageClipPropFrameRange_Source";
        let time = self.source_time(in_args.double(c"OfxPropTime", 0).ok_or(FAILED)?)?;
        let (wish, Span { rate, range: (first, last), .. }) = (self.wish()?, self.span()?);
        let (told, doubles) = (self.listen(in_args, time), self.doubles(&wish));
        let per_field = wish.is_per_field(rate) && told.is_none_or(|told| told.timing(first, true).twice);
        let depth = if wish.deep { Depth::SIXTEEN } else { Depth::EIGHT };
        let layout = lock(&self.state).layout;
        let format = Format { depth, ..layout.map_or(FORMAT, |layout| layout.format()) };
        let same = |reach: &&Reach| (&reach.wish, reach.per_field, reach.format) == (&wish, per_field, format);
        let known = lock(&REACHES).iter().find(same).map(|reach| (reach.before, reach.after));
        let (before, after) = match known {
            Some(reach) => reach,
            None => {
                let Ok((before, after)) = wish.params_for(per_field).and_then(|p| hosted::reach(format, &p)) else {
                    // Un réglage impossible se dira au rendu, où l'on peut s'expliquer.
                    return Ok(REPLY_DEFAULT);
                };
                let mut reaches = lock(&REACHES);
                reaches.truncate(REACHES_KEPT - 1);
                reaches.push_front(Reach { wish, per_field, format, before, after });
                (before, after)
            }
        };
        // Et un instant de plus de chaque côté, pour voir où l'image change, quand il faut le deviner.
        let step = if per_field && !doubles && told.is_none() { 2.0 } else { 1.0 };
        let more = if told.is_none() { 1.0 } else { 0.0 };
        let (from, to) = (time - step * before as f64 - more, time + step * after as f64 + more);
        out_args.set_double(RANGE, 0, from.max(first).min(time));
        out_args.set_double(RANGE, 1, to.min(last).max(time));
        Ok(OK)
    }

    fn image(&self, clip: Handle, time: f64) -> Option<Image<'_>> {
        Image::of(self.suites.effect, self.suites.property, clip, time)
    }

    fn render(&self, in_args: Props) -> Result<Status, Status> {
        let time = in_args.double(c"OfxPropTime", 0).ok_or(FAILED)?;
        let output = self.image(self.output, time).ok_or(FAILED)?;
        let shown = self.image(self.source, self.source_time(time)?);
        let shown = shown.ok_or_else(|| "the source gives no image".to_string());
        let done = shown.and_then(|shown| {
            if !is_full_size(in_args) {
                return output.write::<u8>(&shown, None);
            }
            let told = self.listen(in_args, time);
            lock(&self.state).layout = Some(shown.layout);
            let wish = self.wish().map_err(mute)?;
            if wish.deep {
                self.draw::<u16>(wish, time, told, [&shown, &output])
            } else {
                self.draw::<u8>(wish, time, told, [&shown, &output])
            }
        });
        match (&done, self.suites.message) {
            (Ok(()), Some(message)) => {
                unsafe { (message.clear_persistent)(self.effect) };
            }
            (Err(why), Some(message)) => {
                let (kind, id, format) = (c"OfxMessageError", c"qtgmc", c"%s");
                let why = api::text(&format!("QTGMC: {why}"));
                let (kind, id, format, why) = (kind.as_ptr(), id.as_ptr(), format.as_ptr(), why.as_ptr());
                unsafe { (message.set_persistent)(self.effect, kind, id, format, why) };
            }
            _ => {}
        }
        done.map(|()| OK).map_err(|_| FAILED)
    }

    /// Écrit dans `output` ce qu'on fait, à l'instant `time`, de ce que montre l'hôte.
    fn draw<P: Level>(
        &self,
        wish: Wish,
        time: f64,
        told: Option<Told>,
        [shown, output]: [&Image; 2],
    ) -> Result<(), String> {
        let moment = self.moment::<P>(wish, time, told, shown)?;
        let frame = self.frame_at(&moment)?;
        output.write(shown, Some((&frame, &moment.matrix)))
    }

    /// Ce que montre l'hôte à l'instant `time`, et ce qu'on nous demande d'en faire.
    fn moment<P: Level>(&self, wish: Wish, time: f64, told: Option<Told>, shown: &Image) -> Result<Moment<P>, String> {
        let span = self.span().map_err(mute)?;
        let hd = match wish.menus[MATRIX] {
            0 => shown.layout.h > 576,
            choice => choice == 2,
        };
        let linear = match wish.menus[LIGHT] {
            0 => self.suites.linear,
            choice => choice == 2,
        };
        let matrix = Matrix::new(hd, shown.layout.is_byte(), linear, P::DEPTH);
        Ok(Moment { wish, span, time, layout: shown.layout, matrix, now: shown.read(&matrix), told })
    }

    /// L'image à rendre à cet instant.
    fn frame_at<P: Level>(&self, moment: &Moment<P>) -> Result<Arc<Frame<P>>, String> {
        // On reprend la chaîne d'avant, tant que rien n'a changé : la nôtre, ou celle que nous laisse un effet parti.
        let kept = P::made(&mut lock(&self.state)).clone();
        let kept = kept.or_else(|| {
            let left = chains::resume(moment)?;
            Some(P::made(&mut lock(&self.state)).insert(left).clone())
        });
        let mut refused = Vec::new();
        if let Some(made) = kept
            && self.suits(&made, moment)
            && let Some(chain) = chains::again(&made.chain, made.position(moment.time).1)
        {
            if let Some(frame) = self.frame_of(&made, &chain, moment)? {
                return Ok(frame);
            }
            refused.push(chain);
        }
        // Sinon on en prend une autre, et jamais celle qu'on vient de prendre en défaut : ce qu'elle a calculé d'avance
        // vient peut-être de l'image qui n'était pas la bonne.
        for _ in 0..TRIES {
            let (mut made, params) = self.make(moment)?;
            let (image, n) = made.position(moment.time);
            let chain = chains::open(&made.purpose, &params, n, (image, &moment.now), &refused)?;
            made.chain = Arc::downgrade(&chain);
            if let Some(frame) = self.frame_of(&self.keep(made), &chain, moment)? {
                return Ok(frame);
            }
            refused.push(chain);
        }
        Err("the source changes at every look".into())
    }

    /// Retient `made` pour les images qui viennent. Si un autre fil vient d'en faire autant, la sienne reste : elle
    /// sait déjà ce qu'il a vu.
    fn keep<P: Level>(&self, made: Made<P>) -> Arc<Made<P>> {
        let mut state = lock(&self.state);
        let kept = P::made(&mut state);
        let same = |theirs: &&Arc<Made<P>>| {
            theirs.chain.ptr_eq(&made.chain) && (theirs.timing, theirs.span) == (made.timing, made.span)
        };
        let theirs = kept.as_ref().filter(same).cloned();
        kept.insert(theirs.unwrap_or_else(|| Arc::new(made))).clone()
    }

    /// Ce qu'on avait monté convient-il encore ?
    fn suits<P: Level>(&self, made: &Made<P>, moment: &Moment<P>) -> bool {
        if !made.fits(moment) {
            return false;
        }
        if let Some(told) = &moment.told {
            return made.timing.agrees(told);
        }
        if !made.sure.load(Ordering::Relaxed) {
            let (timing, sure) = self.guess(moment);
            if sure && timing != made.timing {
                return false;
            }
            made.sure.fetch_or(sure, Ordering::Relaxed);
        }
        true
    }

    /// Ce qu'il faut monter pour ce que montre l'hôte à cet instant.
    fn make<P: Level>(&self, moment: &Moment<P>) -> Result<(Made<P>, Params), String> {
        let wish = &moment.wish;
        // Un réglage impossible se dit avant qu'on demande d'autres images : l'hôte n'a rien préparé.
        wish.params()?;
        let (timing, sure) = self.guess(moment);
        let per_field = timing.twice && wish.is_per_field(moment.span.rate);
        let mut p = wish.params_for(per_field)?;
        if wish.menus[FIELD_ORDER] == 0 && !p.given.contains_key("tff") {
            p.tff = Some(!moment.span.lower);
        }
        let purpose = Purpose {
            wish: wish.clone(),
            layout: moment.layout,
            per_field,
            tff: p.tff == Some(true),
            len: timing.count(moment.span.range.1),
        };
        let (span, sure, interlaced) = (moment.span, sure.into(), p.interlaced);
        Ok((Made { purpose, span, timing, sure, interlaced, chain: Weak::new(), past: Mutex::default() }, p))
    }

    /// Où se trouve la source dans le temps du montage : l'hôte le dit, ou bien on le devine, d'après sa cadence et
    /// trois instants qui se suivent.
    fn guess<P: Level>(&self, moment: &Moment<P>) -> (Timing, bool) {
        let (time, Span { rate, range, .. }) = (moment.time, moment.span);
        if self.doubles(&moment.wish) {
            return (Timing::doubled(range.0), true);
        }
        let per_field = moment.wish.is_per_field(rate);
        if let Some(told) = &moment.told {
            return (told.timing(range.0, per_field || rate >= timing::FAST), true);
        }
        let changed = |time: f64| {
            let within = per_field && (range.0..=range.1).contains(&time);
            let there = within.then(|| self.image(self.source, time)).flatten()?;
            Some(!looks_like(&there.read(&moment.matrix), &moment.now))
        };
        let (timing, sure) = Timing::guess(range.0, per_field, time, [changed(time - 1.0), changed(time + 1.0)]);
        // On demande deux images par image : même si la source en a déjà cinquante, on les fait.
        let forced = moment.wish.menus[FRAME_RATE] == 1 && !timing.twice;
        if forced { (Timing::new(range.0, true), true) } else { (timing, sure) }
    }

    /// L'image de cet instant ; ou rien, si la source n'est pas celle que connaît cette chaîne.
    fn frame_of<P: Level>(
        &self,
        made: &Made<P>,
        chain: &Chain<P>,
        moment: &Moment<P>,
    ) -> Result<Option<Arc<Frame<P>>>, String> {
        let (image, n) = made.position(moment.time);
        let plan = chain.plan(n);
        let mut loan = chain.lend(plan.sources.clone());

        // Quand le film se déroule, on ne compare que l'image du moment : les autres ont eu ou auront leur tour. Sinon,
        // l'hôte y revient peut-être parce qu'on a changé quelque chose, et l'on revoit toutes celles qu'on connaît.
        let unrolls = lock(&made.past).unrolls(n);

        // Au bout du clip, la dernière image, dès que l'hôte n'en a plus d'autre.
        let mut last: Option<Frame<P>> = None;
        for i in plan.sources.clone() {
            // Celles qu'apporte une autre copie de l'effet, on les regarde une fois aussi : voit-elle le même film ?
            if loan.get(i).is_some() && unrolls && i != image && lock(&made.past).checked.contains(&i) {
                continue;
            }
            let ours = match &last {
                _ if i == image => moment.now.clone(),
                Some(last) => last.clone(),
                None => {
                    let (found, frame) = self.source_image(made.timing, moment, i)?;
                    last = (found < i && i > image).then(|| frame.clone());
                    frame
                }
            };
            if !chain.recognises(&mut loan, i, &ours)? {
                return Ok(None);
            }
        }
        // Quand DaVinci Resolve prépare un aperçu, et n'a pas l'image qu'on lui demande, il redonne sans le dire la
        // dernière qu'il a. Celles qui se répètent, on les redemandera donc, jusqu'à ce qu'il les montre lui-même.
        let sure = plan.sources.clone().filter(|&i| i == image || !chain.repeats(i));
        lock(&made.past).checked.extend(sure);
        if unsafe { (self.suites.effect.abort)(self.effect) } != 0 {
            return Err("stopped".into());
        }
        let frame = chain.compute(&plan, loan);
        // En 4K, ce calcul peut durer plus longtemps qu'on ne garde une chaîne oisive.
        chain.touch();
        frame.map(Some)
    }

    /// L'image `n` de la source, ou la dernière avant elle, et son rang : au bout du clip, certains hôtes en promettent
    /// une de trop, et d'autres ne disent pas où il finit.
    fn source_image<P: Level>(
        &self,
        timing: Timing,
        moment: &Moment<P>,
        n: usize,
    ) -> Result<(usize, Frame<P>), String> {
        let mut near = (n.saturating_sub(4)..=n).rev();
        let found = near.find_map(|n| Some((n, self.image(self.source, timing.time_of(n, moment.time))?)));
        let (found, image) = found.ok_or_else(|| format!("the editor gives no image {n}"))?;
        Ok((found, image.read(&moment.matrix)))
    }
}

/// Quand l'hôte ne répond pas à une question toute simple.
fn mute(_: Status) -> String {
    "the editor does not say what to do".into()
}

/// Est-ce la même image, à un niveau de 8 bits près ?
///
/// L'hôte peut la fabriquer de deux façons, selon qu'il la montre ou qu'on la lui demande d'avance : BananaV, par
/// exemple. De l'une à l'autre, un point sur cent mille est arrondi autrement. On ne s'en émeut pas : un niveau de plus
/// ou de moins ne se voit pas, et recommencer à chaque image coûterait vingt fois le travail.
fn looks_like<P: Level>(a: &Frame<P>, b: &Frame<P>) -> bool {
    let one = P::new(P::DEPTH.scale(1));
    a.planes.iter().zip(&b.planes).all(|(a, b)| {
        let gap = |a: &[P], b: &[P]| a.iter().zip(b).fold(P::default(), |gap, (a, b)| a.abs_diff(*b).max(gap));
        let near = |(a, b): (&[P], &[P])| gap(a, b) <= one;
        let alike = || a.data.chunks(4096).zip(b.data.chunks(4096)).all(near);
        (a.w, a.h) == (b.w, b.h) && (Arc::ptr_eq(&a.data, &b.data) || alike())
    })
}
