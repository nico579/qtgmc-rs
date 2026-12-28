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
//! prévienne. Or nous gardons en mémoire ce que nous avons calculé des images d'avant. On retient donc une empreinte de
//! chacune, on la compare à ce que l'hôte montre à présent, et l'on repart de zéro si elle a changé.

mod api;
mod colour;
mod image;
#[cfg(test)]
mod tests;
mod timing;

use api::{
    EffectSuite, FAILED, Handle, Host, MISSING_HOST_FEATURE, MessageSuite, OK, ParameterSuite, Plugin, PropertySuite,
    Props, REPLY_DEFAULT, Status,
};
use colour::Matrix;
use image::{FORMAT, Image, Layout};
use qtgmc::hosted::{self, Hosted};
use qtgmc::plane::Frame;
use qtgmc::qtgmc::Params;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::{CStr, c_char, c_int};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use timing::Timing;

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

const MENUS: [Menu; 4] = [
    Menu {
        name: c"preset",
        label: c"Preset",
        hint: c"How much care to take. Slower is QTGMC's own choice; Faster is about three times as fast.",
        choices: &[
            c"Placebo",
            c"Very Slow",
            c"Slower",
            c"Slow",
            c"Medium",
            c"Fast",
            c"Faster",
            c"Very Fast",
            c"Super Fast",
            c"Ultra Fast",
            c"Draft",
        ],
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
                the video: 50 for 25, 59.94 for 29.97. Automatic looks at the timeline.",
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
];
/// Leurs rangs.
const PRESET: usize = 0;
const FIELD_ORDER: usize = 1;
const FRAME_RATE: usize = 2;
const MATRIX: usize = 3;

const SETTINGS: &CStr = c"settings";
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
        b"OfxImageEffectActionGetClipPreferences" => {
            // Un même instant de la source donne deux images différentes : l'hôte ne doit pas réemployer la première.
            props(out_args).set_int(c"OfxImageEffectFrameVarying", 1);
            props(out_args).set_text(c"OfxImageClipPropFieldOrder", 0, c"OfxFieldNone");
            Ok(OK)
        }
        b"OfxImageEffectActionGetFramesNeeded" => instance()?.frames_needed(props(in_args), props(out_args)),
        b"OfxImageEffectActionIsIdentity" => is_identity(props(in_args), props(out_args)),
        b"OfxImageEffectActionRender" => instance()?.render(props(in_args)),
        b"OfxActionPurgeCaches" => {
            lock(&instance()?.state).made = None;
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
        *lock(&SUITES) = Some(Suites { property, effect, parameter, message });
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
    let hint = c"Let the graphics card do part of the work: the same images, sooner.";
    define(c"OfxParamTypeBoolean", OPENCL, c"Use the graphics card", hint)?.set_int(c"OfxParamPropDefault", 0);
    Ok(OK)
}

/// Quand l'hôte montre l'image en petit pour aller plus vite, ses lignes ne sont plus celles des trames : il n'y a rien
/// à désentrelacer, et il peut prendre la source telle quelle.
fn is_identity(in_args: Props, out_args: Props) -> Result<Status, Status> {
    if is_full_size(in_args) {
        return Ok(REPLY_DEFAULT);
    }
    out_args.set_text(c"OfxPropName", 0, c"Source");
    out_args.set_double(c"OfxPropTime", 0, in_args.double(c"OfxPropTime", 0).ok_or(FAILED)?);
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
    opencl: Handle,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// La chaîne en service, et ce pour quoi on l'a montée.
    made: Option<Made>,
    /// Jusqu'où il faut lire dans la source, et ce qui l'a décidé : on ne le mesure qu'une fois.
    reach: Option<Reach>,
}

struct Reach {
    wish: Wish,
    per_field: bool,
    before: usize,
    after: usize,
}

/// Ce que demande l'utilisateur.
#[derive(Clone, PartialEq)]
struct Wish {
    menus: [c_int; MENUS.len()],
    settings: String,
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

/// Une chaîne montée pour ce clip, ces réglages et cette taille.
struct Made {
    wish: Wish,
    layout: Layout,
    range: (f64, f64),
    matrix: Matrix,
    timing: Timing,
    /// A-t-on vu l'image changer, et donc où commence chacune ?
    sure: bool,
    /// La source est entrelacée : elle donne une image par trame, donc deux par image.
    interlaced: bool,
    hosted: Hosted,
    /// L'empreinte de chaque image de la source déjà vue. Si l'une a changé, ce qu'on en a calculé ne vaut plus rien.
    seen: HashMap<usize, u64>,
    /// Les dernières images rendues.
    recent: VecDeque<usize>,
}

/// Combien on en retient. C'est aussi de combien d'images un hôte à plusieurs fils peut les demander en désordre.
const RECENT: usize = 64;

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
            drop(unsafe { Box::from_raw(ours.cast::<Instance>()) });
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
        Ok(Wish { menus, settings: settings.unwrap_or_default(), opencl: int(self.opencl)? != 0 })
    }

    fn source_props(&self) -> Result<Props<'_>, Status> {
        let set = handle(|to| unsafe { (self.suites.effect.clip_get_property_set)(self.source, to) })?;
        Ok(Props { suite: self.suites.property, set })
    }

    /// La cadence du montage, et les instants où le clip a des images. Si l'hôte n'en dit rien, il n'a pas de fin.
    fn span(&self) -> Result<(f64, (f64, f64)), Status> {
        let clip = self.source_props()?;
        let range = |i| clip.double(c"OfxImageEffectPropFrameRange", i);
        let range = match (range(0), range(1)) {
            (Some(first), Some(last)) if last > first => (first, last),
            _ => (0.0, 1e9),
        };
        Ok((clip.double(c"OfxImageEffectPropFrameRate", 0).unwrap_or(0.0), range))
    }

    /// Les instants dont on aura besoin pour rendre celui-ci. Les réglages disent combien d'images de la source ; dans
    /// un montage rapide, chacune prend deux instants.
    fn frames_needed(&self, in_args: Props, out_args: Props) -> Result<Status, Status> {
        const RANGE: &CStr = c"OfxImageClipPropFrameRange_Source";
        let time = in_args.double(c"OfxPropTime", 0).ok_or(FAILED)?;
        let (wish, (rate, (first, last))) = (self.wish()?, self.span()?);
        let per_field = wish.is_per_field(rate);
        let mut state = lock(&self.state);
        let known = state.reach.take().filter(|reach| (&reach.wish, reach.per_field) == (&wish, per_field));
        let reach = match known {
            Some(reach) => reach,
            None => match wish.params_for(per_field).and_then(|p| hosted::reach(FORMAT, &p)) {
                Ok((before, after)) => Reach { wish, per_field, before, after },
                // Un réglage impossible se dira au rendu, où l'on peut s'expliquer.
                Err(_) => return Ok(REPLY_DEFAULT),
            },
        };
        // Et un instant de plus de chaque côté, pour voir où l'image change.
        let step = if per_field { 2.0 } else { 1.0 };
        let (from, to) = (time - step * reach.before as f64 - 1.0, time + step * reach.after as f64 + 1.0);
        state.reach = Some(reach);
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
        let shown = self.image(self.source, time).ok_or_else(|| "the source gives no image".to_string());
        let done = shown.and_then(|shown| {
            if !is_full_size(in_args) {
                return output.write(&shown, None);
            }
            let (frame, matrix) = self.frame_at(&mut lock(&self.state).made, time, &shown)?;
            output.write(&shown, Some((&frame, &matrix)))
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

    /// L'image à rendre à l'instant `time`, où l'hôte montre `shown`.
    fn frame_at(&self, kept: &mut Option<Made>, time: f64, shown: &Image) -> Result<(Arc<Frame>, Matrix), String> {
        let mute = |_: Status| "the editor does not say what to do".to_string();
        let (wish, (rate, range)) = (self.wish().map_err(mute)?, self.span().map_err(mute)?);
        // Au besoin, on s'y reprend avec une chaîne neuve.
        for fresh in [false, true] {
            let same = |made: &Made| (&made.wish, made.layout, made.range) == (&wish, shown.layout, range);
            let made = match kept.take().filter(|made| !fresh && same(made)) {
                Some(made) => made,
                None => self.make(&wish, shown.layout, rate, range, time)?,
            };
            let made = kept.insert(made);
            if let Some(frame) = self.frame_of(made, rate, time, shown)? {
                return Ok((frame, made.matrix));
            }
        }
        Err("the source changes at every look".into())
    }

    /// Monte la chaîne qui convient à ce que montre l'hôte à l'instant `time`.
    fn make(&self, wish: &Wish, layout: Layout, rate: f64, range: (f64, f64), time: f64) -> Result<Made, String> {
        // Un réglage impossible se dit avant qu'on demande quoi que ce soit : l'hôte n'a rien préparé.
        wish.params()?;
        let hd = match wish.menus[MATRIX] {
            0 => layout.h > 576,
            choice => choice == 2,
        };
        let matrix = Matrix::new(hd, layout.is_byte());
        let (timing, sure) = self.guess(wish, &matrix, rate, range, time);
        let mut p = wish.params_for(timing.twice)?;
        if wish.menus[FIELD_ORDER] == 0 && !p.given.contains_key("tff") {
            let order = self.source_props().ok().and_then(|clip| clip.text(c"OfxImageClipPropFieldOrder"));
            p.tff = Some(order.as_deref() != Some("OfxFieldLower"));
        }
        let hosted = Hosted::new(layout.format(), (25, 1), timing.count(range.1), &p)?;
        let (wish, interlaced) = (wish.clone(), p.interlaced);
        let (seen, recent) = (HashMap::new(), VecDeque::new());
        Ok(Made { wish, layout, range, matrix, timing, sure, interlaced, hosted, seen, recent })
    }

    /// Où se trouve la source dans le temps du montage, d'après sa cadence et trois instants qui se suivent.
    fn guess(&self, wish: &Wish, matrix: &Matrix, rate: f64, range: (f64, f64), time: f64) -> (Timing, bool) {
        let per_field = wish.is_per_field(rate);
        let look = |time: f64| {
            let within = per_field && (range.0..=range.1).contains(&time);
            within.then(|| self.image(self.source, time)).flatten().map(|image| image.read(matrix))
        };
        let (before, now, after) = (look(time - 1.0), look(time), look(time + 1.0));
        let changed = |a: &Option<Frame>, b: &Option<Frame>| Some(a.as_ref()? != b.as_ref()?);
        let changes = [changed(&before, &now), changed(&now, &after)];
        let (timing, sure) = Timing::guess(range.0, per_field, time, changes);
        // On demande deux images par image : même si la source en a déjà cinquante, on les fait.
        let forced = wish.menus[FRAME_RATE] == 1 && !timing.twice;
        if forced { (Timing::new(range.0, true), true) } else { (timing, sure) }
    }

    /// L'image de cet instant, où l'hôte montre `shown` ; ou rien, si la source n'est plus celle qu'on connaissait.
    fn frame_of(&self, made: &mut Made, rate: f64, time: f64, shown: &Image) -> Result<Option<Arc<Frame>>, String> {
        if !made.sure {
            let (timing, sure) = self.guess(&made.wish, &made.matrix, rate, made.range, time);
            if sure && timing != made.timing {
                return Ok(None);
            }
            made.sure = sure;
        }
        let (timing, matrix) = (made.timing, made.matrix);
        let (image, field) = timing.position(time);
        let n = if made.interlaced && timing.twice { 2 * image + field } else { image };
        let plan = made.hosted.plan(n);

        // Quand le film se déroule, on ne compare que l'image du moment : les autres ont eu ou auront leur tour. Sinon,
        // l'hôte y revient peut-être parce qu'on a changé quelque chose, et l'on revoit toutes celles qu'on connaît.
        let near = made.recent.back().is_some_and(|last| last.abs_diff(n) <= RECENT);
        let looks = if near && !made.recent.contains(&n) { image..image + 1 } else { plan.sources.clone() };
        let known: Vec<_> = looks.filter(|n| made.seen.contains_key(n)).collect();
        made.recent.push_back(n);
        if made.recent.len() > RECENT {
            made.recent.pop_front();
        }

        let mut changed = false;
        let mut look = |n: usize| {
            let frame = if n == image {
                shown.read(&matrix)
            } else {
                // Au bout du clip, certains hôtes promettent une image de trop : on répète alors la dernière.
                let mut near = (n.saturating_sub(4)..=n).rev();
                let found = near.find_map(|n| self.image(self.source, timing.time_of(n)));
                found.ok_or_else(|| format!("the editor gives no image {n}"))?.read(&matrix)
            };
            let print = fingerprint(&frame);
            changed |= *made.seen.entry(n).or_insert(print) != print;
            if changed { Err("the source has changed".to_string()) } else { Ok(frame) }
        };
        let mut looked = BTreeMap::new();
        let done = known.into_iter().try_for_each(|n| look(n).map(|frame| drop(looked.insert(n, frame))));
        let done = done.and_then(|()| {
            if unsafe { (self.suites.effect.abort)(self.effect) } != 0 {
                return Err("stopped".into());
            }
            made.hosted.render(&plan, |n| looked.remove(&n).map_or_else(|| look(n), Ok))
        });
        if changed { Ok(None) } else { done.map(Some) }
    }
}

fn fingerprint(frame: &Frame) -> u64 {
    let mut hasher = DefaultHasher::new();
    frame.planes.iter().for_each(|plane| plane.data.hash(&mut hasher));
    hasher.finish()
}
