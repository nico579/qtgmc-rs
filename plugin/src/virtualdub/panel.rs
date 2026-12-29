//! Le dialogue des réglages.
//!
//! Windows ouvre un dialogue d'après sa description. Un programme la garde d'ordinaire dans ses ressources, qu'un
//! compilateur à part a préparées ; on peut aussi la lui donner en mémoire, et c'est ce que nous faisons. Elle dit où va
//! chaque élément. Windows s'occupe du reste, et nous appelle ([`procedure`]) quand on touche à l'un d'eux.
//!
//! Un changement prend effet aussitôt, pour que l'aperçu le montre. *Cancel* remet ce qu'il y avait.

use super::api::{Preview, Window};
use super::{Choices, Film, lock, prepare};
use crate::{PRESETS, guarded};
use qtgmc::clip::Format;
use qtgmc::pixel::Depth;
use std::ffi::c_void;
use std::ptr::null;
use std::sync::Mutex;

/// Les numéros des éléments. Windows a déjà choisi les deux premiers, et envoie le second quand on ferme le dialogue.
const OK: u16 = 1;
const CANCEL: u16 = 2;
const PREVIEW: u16 = 3;
const PRESET: u16 = 10;
const FIELD_ORDER: u16 = 11;
const IMAGES: u16 = 12;
const SETTINGS: u16 = 13;
const OPENCL: u16 = 14;
/// Un texte, dont on ne parlera plus.
const NONE: u16 = 0xFFFF;

const FIELD_ORDERS: [&str; 2] = ["Top field first", "Bottom field first"];
const RATES: [&str; 2] = ["One per field", "One per frame"];

/// Ce que Windows sait mettre dans un dialogue, et le numéro qu'il lui donne.
#[derive(Clone, Copy)]
enum Kind {
    Button = 0x80,
    Edit = 0x81,
    Label = 0x82,
    Menu = 0x85,
}

/// Un élément : son numéro, sa place (gauche, haut, largeur, hauteur) et son texte.
///
/// Les distances se comptent en fractions d'une lettre, un quart de sa largeur et un huitième de sa hauteur : le
/// dialogue suit ainsi la taille des caractères. Un `&` souligne la lettre qui, avec Alt, mène à l'élément suivant.
struct Item(Kind, u16, [i16; 4], &'static str);

const SIZE: [i16; 2] = [286, 136];
#[rustfmt::skip]
const ITEMS: [Item; 16] = [
    Item(Kind::Label,  NONE,        [7, 9, 50, 9],       "&Preset:"),
    Item(Kind::Menu,   PRESET,      [60, 7, 82, 160],    ""),
    Item(Kind::Label,  NONE,        [148, 9, 132, 9],    "Faster takes about a third of the time."),
    Item(Kind::Label,  NONE,        [7, 26, 50, 9],      "&Field order:"),
    Item(Kind::Menu,   FIELD_ORDER, [60, 24, 82, 60],    ""),
    Item(Kind::Label,  NONE,        [148, 26, 132, 9],   "If motion jerks back and forth, change it."),
    Item(Kind::Label,  NONE,        [7, 43, 50, 9],      "&Images:"),
    Item(Kind::Menu,   IMAGES,      [60, 41, 82, 60],    ""),
    Item(Kind::Label,  NONE,        [148, 43, 132, 9],   "One per field doubles the frame rate."),
    Item(Kind::Label,  NONE,        [7, 60, 50, 9],      "&More settings:"),
    Item(Kind::Edit,   SETTINGS,    [60, 58, 219, 13],   ""),
    Item(Kind::Label,  NONE,        [60, 74, 219, 9],    "As on the command line: TR2=3 Sharpness=0.8 EZDenoise=2"),
    Item(Kind::Button, OPENCL,      [60, 90, 219, 10],   "&Use the graphics card: the same images, often sooner"),
    Item(Kind::Button, PREVIEW,     [7, 115, 70, 14],    "Show pre&view"),
    Item(Kind::Button, OK,          [175, 115, 50, 14],  "OK"),
    Item(Kind::Button, CANCEL,      [229, 115, 50, 14],  "Cancel"),
];

/// La description du dialogue, telle que Windows la lit : des mots de 16 bits, où chaque élément commence à une
/// adresse multiple de quatre.
fn description(title: &str) -> Vec<u32> {
    const CHILD: u32 = 0x4000_0000;
    const VISIBLE: u32 = 0x1000_0000;
    const TAB_STOP: u32 = 0x0001_0000;
    // Un cadre, un titre et sa croix, dans les caractères du système. Le dialogue s'ouvre en haut à gauche, comme ceux
    // de VirtualDub : l'aperçu se met à sa droite, et n'a que la place qui reste.
    const FRAME: u32 = 0x8000_0000 | 0x00C0_0000 | 0x0008_0000 | 0x80 | 0x48;

    let halves = |n: u32| [n as u16, (n >> 16) as u16];
    let text = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let mut words: Vec<u16> = Vec::new();
    words.extend(halves(FRAME));
    words.extend([0, 0, ITEMS.len() as u16, 0, 0, SIZE[0] as u16, SIZE[1] as u16]);
    // Ni menu, ni sorte particulière de fenêtre.
    words.extend([0, 0]);
    words.extend(text(title));
    words.push(8);
    words.extend(text("MS Shell Dlg"));
    for Item(kind, id, place, label) in &ITEMS {
        words.resize(words.len().next_multiple_of(2), 0);
        let (style, border) = match (kind, *id) {
            (Kind::Label, _) => (0, 0),
            // Un menu qu'on déroule, une ligne à remplir, une case à cocher, le bouton que presse la touche Entrée.
            (Kind::Menu, _) => (TAB_STOP | 0x0020_0000 | 3, 0),
            (Kind::Edit, _) => (TAB_STOP | 0x80, 0x200),
            (Kind::Button, OPENCL) => (TAB_STOP | 3, 0),
            (Kind::Button, OK) => (TAB_STOP | 1, 0),
            (Kind::Button, _) => (TAB_STOP, 0),
        };
        words.extend(halves(CHILD | VISIBLE | style));
        words.extend(halves(border));
        words.extend(place.map(|n| n as u16));
        words.extend([*id, 0xFFFF, *kind as u16]);
        words.extend(text(label));
        words.push(0);
    }
    words.resize(words.len().next_multiple_of(2), 0);
    words.chunks(2).map(|pair| u32::from(pair[0]) | u32::from(pair[1]) << 16).collect()
}

/// Ce que le dialogue sait pendant qu'il est ouvert.
struct Panel<'a> {
    choices: &'a Mutex<Choices>,
    preview: *mut Preview,
}

/// Ouvre le dialogue, et attend qu'on le ferme. Vrai si l'on a dit oui.
pub fn open(parent: Window, choices: &Mutex<Choices>, preview: *mut Preview) -> bool {
    let before = lock(choices).clone();
    let panel = Panel { choices, preview };
    let description = description(&format!("QTGMC {}", qtgmc::VERSION));
    // SAFETY : la description et `panel` restent là jusqu'à la fermeture du dialogue, qui a lieu avant le retour.
    let answer = unsafe {
        DialogBoxIndirectParamW(null(), description.as_ptr(), parent, procedure, (&raw const panel) as isize)
    };
    let accepted = answer == OK as isize;
    if !accepted {
        *lock(choices) = before;
    }
    accepted
}

/// Windows nous appelle ici pour tout ce qui arrive au dialogue. On répond 1 à ce dont on s'est occupé.
unsafe extern "system" fn procedure(dialog: Window, message: u32, wide: usize, long: isize) -> isize {
    const INITIALIZE: u32 = 0x110;
    const COMMAND: u32 = 0x111;
    /// La place que Windows laisse à qui a ouvert le dialogue, après deux adresses qu'il se garde.
    const USER: i32 = 2 * size_of::<usize>() as i32;

    let done = guarded(|| unsafe {
        if message == INITIALIZE {
            SetWindowLongPtrW(dialog, USER, long);
        }
        let panel = (GetWindowLongPtrW(dialog, USER) as *const Panel).as_ref();
        let (Some(panel), INITIALIZE | COMMAND) = (panel, message) else { return Ok(0) };
        if message == INITIALIZE {
            panel.show(dialog);
        } else {
            panel.act(dialog, wide as u16, (wide >> 16) as u16);
        }
        Ok(1)
    });
    done.unwrap_or(0)
}

// SAFETY, pour les fonctions qui suivent : Windows garde le dialogue ouvert tant qu'il nous appelle.
impl Panel<'_> {
    /// Remplit le dialogue qui vient de s'ouvrir.
    unsafe fn show(&self, dialog: Window) {
        const ADD: u32 = 0x143;
        const CHOOSE: u32 = 0x14E;
        let choices = lock(self.choices).clone();
        let presets: Vec<&str> = PRESETS.iter().map(|preset| preset.to_str().unwrap()).collect();
        let menus: [(u16, &[&str], usize); 3] = [
            (PRESET, &presets, choices.preset),
            (FIELD_ORDER, &FIELD_ORDERS, choices.bottom_first.into()),
            (IMAGES, &RATES, choices.one_per_frame.into()),
        ];
        unsafe {
            for (id, lines, chosen) in menus {
                for line in lines {
                    SendDlgItemMessageW(dialog, id.into(), ADD, 0, wide(line).as_ptr() as isize);
                }
                SendDlgItemMessageW(dialog, id.into(), CHOOSE, chosen, 0);
            }
            SetDlgItemTextW(dialog, SETTINGS.into(), wide(&choices.more).as_ptr());
            CheckDlgButton(dialog, OPENCL.into(), choices.opencl.into());
            let button = GetDlgItem(dialog, PREVIEW.into());
            match self.preview.as_ref() {
                Some(preview) => ((*preview.table).init_button)(self.preview, button),
                None => _ = EnableWindow(button, 0),
            }
        }
    }

    /// Ce que montre le dialogue.
    unsafe fn read(&self, dialog: Window) -> Choices {
        const CHOSEN: u32 = 0x147;
        let mut text = [0; 2048];
        unsafe {
            let chosen = |id: u16| SendDlgItemMessageW(dialog, id.into(), CHOSEN, 0, 0).max(0) as usize;
            let len = GetDlgItemTextW(dialog, SETTINGS.into(), text.as_mut_ptr(), text.len() as i32) as usize;
            Choices {
                preset: chosen(PRESET),
                bottom_first: chosen(FIELD_ORDER) == 1,
                one_per_frame: chosen(IMAGES) == 1,
                opencl: IsDlgButtonChecked(dialog, OPENCL.into()) == 1,
                more: String::from_utf16_lossy(&text[..len]).trim().to_string(),
            }
        }
    }

    /// On a touché à l'élément `id` ; `event` dit comment.
    unsafe fn act(&self, dialog: Window, id: u16, event: u16) {
        const CLICKED: u16 = 0;
        const CHOSEN: u16 = 1;
        const LEFT: u16 = 0x200;
        unsafe {
            match (id, event) {
                (OK, CLICKED) => {
                    self.change(dialog);
                    // Fermer le dialogue, ou en ouvrir un autre, nous rappelle ici : le verrou doit être rendu avant.
                    let choices = lock(self.choices).clone();
                    match check(&choices) {
                        Ok(()) => _ = EndDialog(dialog, OK as isize),
                        Err(text) => {
                            const WARNING: u32 = 0x30;
                            MessageBoxW(dialog, wide(&text).as_ptr(), wide("QTGMC").as_ptr(), WARNING);
                        }
                    }
                }
                (CANCEL, CLICKED) => _ = EndDialog(dialog, CANCEL as isize),
                (PREVIEW, CLICKED) => {
                    if let Some(preview) = self.preview.as_ref() {
                        ((*preview.table).toggle)(self.preview, dialog);
                    }
                }
                (OPENCL, CLICKED) | (PRESET | FIELD_ORDER | IMAGES, CHOSEN) | (SETTINGS, LEFT) => self.change(dialog),
                _ => (),
            }
        }
    }

    /// Retient ce que montre le dialogue, et le fait voir dans l'aperçu.
    unsafe fn change(&self, dialog: Window) {
        unsafe {
            let new = self.read(dialog);
            // L'aperçu va nous relire : le verrou doit être rendu quand on l'appelle.
            if std::mem::replace(&mut *lock(self.choices), new.clone()) == new {
                return;
            }
            if let Some(preview) = self.preview.as_ref() {
                ((*preview.table).redo)(self.preview);
            }
        }
    }
}

/// Ces réglages ont-ils un sens ? On les essaie sur une vidéo ordinaire, celle d'une cassette.
fn check(choices: &Choices) -> Result<(), String> {
    let format = Format { w: 720, h: 576, ssx: 1, ssy: 0, planes: 3, depth: Depth::EIGHT };
    guarded(|| prepare(choices, &Film { format, rate: [25, 1], len: 1 }).map(|_| ()))
}

/// Un texte comme les veut Windows.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

type Procedure = unsafe extern "system" fn(Window, u32, usize, isize) -> isize;

#[link(name = "user32")]
unsafe extern "system" {
    fn DialogBoxIndirectParamW(
        module: *const c_void,
        description: *const u32,
        parent: Window,
        procedure: Procedure,
        long: isize,
    ) -> isize;
    fn EndDialog(dialog: Window, answer: isize) -> i32;
    fn GetDlgItem(dialog: Window, id: i32) -> Window;
    fn SendDlgItemMessageW(dialog: Window, id: i32, message: u32, wide: usize, long: isize) -> isize;
    fn SetDlgItemTextW(dialog: Window, id: i32, text: *const u16) -> i32;
    fn GetDlgItemTextW(dialog: Window, id: i32, text: *mut u16, size: i32) -> u32;
    fn CheckDlgButton(dialog: Window, id: i32, checked: u32) -> i32;
    fn IsDlgButtonChecked(dialog: Window, id: i32) -> u32;
    fn EnableWindow(window: Window, enabled: i32) -> i32;
    // En 32 bits, ces deux-là n'existent que sous leur ancien nom.
    #[cfg_attr(target_pointer_width = "32", link_name = "SetWindowLongW")]
    fn SetWindowLongPtrW(window: Window, index: i32, value: isize) -> isize;
    #[cfg_attr(target_pointer_width = "32", link_name = "GetWindowLongW")]
    fn GetWindowLongPtrW(window: Window, index: i32) -> isize;
    fn MessageBoxW(parent: Window, text: *const u16, title: *const u16, kind: u32) -> i32;
}

#[cfg(test)]
mod tests {
    use super::super::api::{PreviewTable, method};
    use super::*;
    use std::cell::Cell;
    use std::ptr::null_mut;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateDialogIndirectParamW(
            module: *const c_void,
            description: *const u32,
            parent: Window,
            procedure: Procedure,
            long: isize,
        ) -> Window;
        fn DestroyWindow(window: Window) -> i32;
        fn SendMessageW(window: Window, message: u32, wide: usize, long: isize) -> isize;
        fn IsWindowEnabled(window: Window) -> i32;
    }

    /// Un aperçu qui ne montre rien, mais compte ce qu'on lui demande.
    #[repr(C)]
    struct Counter {
        preview: Preview,
        redone: Cell<usize>,
        toggled: Cell<usize>,
        button: Cell<Window>,
    }

    static COUNTER: PreviewTable = {
        method! {
            fn is_enabled(_preview: *mut Preview) -> bool {
                true
            }
            fn toggle(preview: *mut Preview, _window: Window) {
                let counter = unsafe { &*preview.cast::<Counter>() };
                counter.toggled.set(counter.toggled.get() + 1);
            }
            fn redo(preview: *mut Preview) {
                let counter = unsafe { &*preview.cast::<Counter>() };
                counter.redone.set(counter.redone.get() + 1);
            }
            fn init_button(preview: *mut Preview, button: Window) {
                unsafe { &*preview.cast::<Counter>() }.button.set(button);
            }
        }
        PreviewTable { callbacks: [null(); 2], is_enabled, toggle, others: [null(); 2], redo, undo: null(), init_button }
    };
    // SAFETY : cette table ne change jamais.
    unsafe impl Sync for PreviewTable {}

    /// Le dialogue, ouvert sans être montré : Windows accepte sa description, et chaque geste arrive où il faut.
    #[test]
    fn the_dialog_shows_the_settings_and_changes_them() {
        const COMMAND: u32 = 0x111;
        const CHOOSE: u32 = 0x14E;
        let mut counter = Counter {
            preview: Preview { table: &COUNTER },
            redone: Cell::new(0),
            toggled: Cell::new(0),
            button: Cell::new(null_mut()),
        };
        let before = Choices { preset: 6, bottom_first: true, more: "TR2=3".into(), ..Choices::default() };
        let choices = Mutex::new(before.clone());
        let panel = Panel { choices: &choices, preview: (&raw mut counter).cast() };
        let template = description("QTGMC");
        // SAFETY : le dialogue est détruit avant `panel`, sur le fil qui l'a créé.
        unsafe {
            let long = (&raw const panel) as isize;
            let dialog = CreateDialogIndirectParamW(null(), template.as_ptr(), null_mut(), procedure, long);
            assert!(!dialog.is_null());
            assert!(panel.read(dialog) == before);
            assert_eq!(counter.button.get(), GetDlgItem(dialog, PREVIEW.into()));

            let touch = |id: u16, event: usize| SendMessageW(dialog, COMMAND, usize::from(id) | event << 16, 0);
            let choose = |id: u16, line: usize| {
                SendDlgItemMessageW(dialog, id.into(), CHOOSE, line, 0);
                touch(id, 1);
            };
            choose(PRESET, 2);
            choose(FIELD_ORDER, 0);
            choose(IMAGES, 1);
            CheckDlgButton(dialog, OPENCL.into(), 1);
            touch(OPENCL, 0);
            SetDlgItemTextW(dialog, SETTINGS.into(), wide(" Sharpness=0.8 ").as_ptr());
            touch(SETTINGS, 0x200);
            touch(PREVIEW, 0);
            // Rien n'a changé depuis : l'aperçu n'est pas refait.
            touch(SETTINGS, 0x200);
            assert_eq!(lock(&choices).write(), "Preset=Slower TFF=True FPSDivisor=2 opencl=True Sharpness=0.8");
            assert_eq!((counter.redone.get(), counter.toggled.get()), (5, 1));
            DestroyWindow(dialog);

            // Sans aperçu, son bouton est éteint.
            let panel = Panel { preview: null_mut(), ..panel };
            let long = (&raw const panel) as isize;
            let dialog = CreateDialogIndirectParamW(null(), template.as_ptr(), null_mut(), procedure, long);
            assert_eq!(IsWindowEnabled(GetDlgItem(dialog, PREVIEW.into())), 0);
            DestroyWindow(dialog);
        }
    }

    #[test]
    fn settings_are_checked_before_the_dialog_closes() {
        let with = |more: &str| Choices { more: more.into(), ..Choices::default() };
        assert!(check(&with("TR2=3 Sharpness=0.8 EZDenoise=2")).is_ok());
        assert!(check(&with("TR2")).unwrap_err().contains("Key=Value"));
        assert!(check(&with("TR2=many")).is_err());
        assert!(check(&with("EdiExt=clip.y4m")).is_err());
    }
}
