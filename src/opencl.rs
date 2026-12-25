//! OpenCL, pour calculer sur la puce graphique.
//!
//! La bibliothèque vient avec le pilote de la carte. On la cherche au lancement, sans l'exiger : si elle
//! manque, le programme se passe de la puce. Ne sont déclarées ici que les fonctions dont on se sert ;
//! leurs noms et leurs nombres sont ceux de la norme de Khronos.

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_ulong, c_void};
use std::ops::{Deref, DerefMut};
use std::ptr::{null, null_mut};
use std::slice::{from_raw_parts, from_raw_parts_mut};
use std::sync::Arc;

type Handle = *mut c_void;
type Callback = *const c_void;

macro_rules! functions {
    ($($name:ident($($arg:ty),*) -> $ret:ty;)*) => {
        #[allow(non_snake_case)]
        struct Functions { $($name: unsafe extern "system" fn($($arg),*) -> $ret,)* }

        impl Functions {
            fn load() -> Option<Functions> {
                let library = library::open()?;
                // SAFETY : la norme fixe la signature de chaque fonction.
                Some(Functions { $($name: unsafe {
                    let name = CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()).ok()?;
                    std::mem::transmute::<Handle, unsafe extern "system" fn($($arg),*) -> $ret>(library::find(library, name)?)
                },)* })
            }
        }
    };
}

functions! {
    clGetPlatformIDs(c_uint, *mut Handle, *mut c_uint) -> c_int;
    clGetDeviceIDs(Handle, u64, c_uint, *mut Handle, *mut c_uint) -> c_int;
    clGetDeviceInfo(Handle, c_uint, usize, *mut c_void, *mut usize) -> c_int;
    clCreateContext(*const isize, c_uint, *const Handle, Callback, *mut c_void, *mut c_int) -> Handle;
    clCreateCommandQueue(Handle, Handle, u64, *mut c_int) -> Handle;
    clCreateProgramWithSource(Handle, c_uint, *const *const c_char, *const usize, *mut c_int) -> Handle;
    clBuildProgram(Handle, c_uint, *const Handle, *const c_char, Callback, *mut c_void) -> c_int;
    clGetProgramBuildInfo(Handle, Handle, c_uint, usize, *mut c_void, *mut usize) -> c_int;
    clCreateKernel(Handle, *const c_char, *mut c_int) -> Handle;
    clSetKernelArg(Handle, c_uint, usize, *const c_void) -> c_int;
    clCreateBuffer(Handle, u64, usize, *mut c_void, *mut c_int) -> Handle;
    clEnqueueWriteBuffer(Handle, Handle, c_uint, usize, usize, *const c_void, c_uint, *const Handle, *mut Handle) -> c_int;
    clEnqueueReadBuffer(Handle, Handle, c_uint, usize, usize, *mut c_void, c_uint, *const Handle, *mut Handle) -> c_int;
    clEnqueueNDRangeKernel(Handle, Handle, c_uint, *const usize, *const usize, *const usize, c_uint, *const Handle, *mut Handle) -> c_int;
    clEnqueueMapBuffer(Handle, Handle, c_uint, u64, usize, usize, c_uint, *const Handle, *mut Handle, *mut c_int) -> *mut c_void;
    clGetEventProfilingInfo(Handle, c_uint, usize, *mut c_void, *mut usize) -> c_int;
    clEnqueueUnmapMemObject(Handle, Handle, *mut c_void, c_uint, *const Handle, *mut Handle) -> c_int;
    clFlush(Handle) -> c_int;
    clGetEventInfo(Handle, c_uint, usize, *mut c_void, *mut usize) -> c_int;
    clReleaseEvent(Handle) -> c_int;
    clReleaseMemObject(Handle) -> c_int;
    clReleaseKernel(Handle) -> c_int;
    clReleaseProgram(Handle) -> c_int;
    clReleaseCommandQueue(Handle) -> c_int;
    clReleaseContext(Handle) -> c_int;
}

#[cfg(windows)]
mod library {
    use super::*;
    unsafe extern "system" {
        fn LoadLibraryExW(name: *const u16, file: Handle, flags: c_ulong) -> Handle;
        fn GetProcAddress(library: Handle, name: *const c_char) -> Handle;
    }

    /// On ne la prend que dans le dossier système : un fichier de ce nom posé à côté du programme n'a pas
    /// à s'exécuter.
    pub fn open() -> Option<Handle> {
        const SYSTEM32_ONLY: c_ulong = 0x800;
        let name: Vec<u16> = "OpenCL.dll\0".encode_utf16().collect();
        // SAFETY : un nom terminé par un zéro.
        let library = unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), SYSTEM32_ONLY) };
        (!library.is_null()).then_some(library)
    }

    pub fn find(library: Handle, name: &CStr) -> Option<Handle> {
        // SAFETY : une bibliothèque ouverte, et un nom terminé par un zéro.
        let function = unsafe { GetProcAddress(library, name.as_ptr()) };
        (!function.is_null()).then_some(function)
    }
}

#[cfg(unix)]
mod library {
    use super::*;
    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> Handle;
        fn dlsym(library: Handle, name: *const c_char) -> Handle;
    }

    pub fn open() -> Option<Handle> {
        const NOW: c_int = 2;
        const NAME: &CStr = if cfg!(target_os = "macos") {
            c"/System/Library/Frameworks/OpenCL.framework/OpenCL"
        } else {
            c"libOpenCL.so.1"
        };
        // SAFETY : un nom terminé par un zéro.
        let library = unsafe { dlopen(NAME.as_ptr(), NOW) };
        (!library.is_null()).then_some(library)
    }

    pub fn find(library: Handle, name: &CStr) -> Option<Handle> {
        // SAFETY : une bibliothèque ouverte, et un nom terminé par un zéro.
        let function = unsafe { dlsym(library, name.as_ptr()) };
        (!function.is_null()).then_some(function)
    }
}

/// Ce qu'on demande d'une puce (cl_device_info).
mod info {
    use std::ffi::c_uint;
    pub const SINGLE_FP_CONFIG: c_uint = 0x101B;
    pub const NAME: c_uint = 0x102B;
    pub const HOST_UNIFIED_MEMORY: c_uint = 0x1035;
}

impl Functions {
    /// Toutes les puces graphiques, de tous les pilotes.
    ///
    /// Les essais prennent tout ce qui parle OpenCL, processeurs compris : l'intégration continue n'a pas de
    /// carte, et éprouve les noyaux par PoCL.
    fn graphics_devices(&self) -> Vec<Handle> {
        let kind: u64 = if cfg!(test) || std::env::var_os("QTGMC_GPU_ALL").is_some() { 0xFFFF_FFFF } else { 4 };
        let mut all = Vec::new();
        // SAFETY : chaque appel reçoit un tampon de la taille qu'il annonce.
        unsafe {
            let (mut platforms, mut count) = ([null_mut(); 16], 0);
            (self.clGetPlatformIDs)(16, platforms.as_mut_ptr(), &mut count);
            for &platform in &platforms[..count.min(16) as usize] {
                let (mut devices, mut count) = ([null_mut(); 16], 0);
                if (self.clGetDeviceIDs)(platform, kind, 16, devices.as_mut_ptr(), &mut count) == 0 {
                    all.extend(&devices[..count.min(16) as usize]);
                }
            }
        }
        all
    }

    /// Un nombre qui décrit la puce, ou zéro si elle n'en dit rien.
    fn number<T: Copy + Default>(&self, id: Handle, what: c_uint) -> T {
        let mut n = T::default();
        // SAFETY : un entier, de la taille annoncée.
        unsafe { (self.clGetDeviceInfo)(id, what, size_of::<T>(), (&raw mut n).cast(), null_mut()) };
        n
    }

    fn text(&self, id: Handle, what: c_uint) -> String {
        let mut text = vec![0u8; 16384];
        // SAFETY : un tampon de la taille annoncée.
        unsafe { (self.clGetDeviceInfo)(id, what, text.len(), text.as_mut_ptr().cast(), null_mut()) };
        CStr::from_bytes_until_nul(&text).map_or(String::new(), |t| t.to_string_lossy().trim().into())
    }
}

/// Essai : faut-il relever les temps ?
pub fn tracing() -> bool {
    std::env::var_os("QTGMC_GPU_TRACE").is_some()
}

/// Essai : toutes les puces, et ce qu'elles disent d'elles-mêmes.
pub fn describe() -> Vec<String> {
    let Some(cl) = Functions::load() else { return vec!["pas de pilote OpenCL".into()] };
    let all = cl.graphics_devices();
    let one = |&id: &Handle| {
        let (text, number) = (|w| cl.text(id, w), |w| cl.number::<u64>(id, w));
        let mhz = cl.number::<c_uint>(id, 0x100C);
        format!(
            "{} | {} | pilote {} | {} | {} unites a {mhz} MHz | memoire {} Mo, propre : {} | groupe au plus {} | calcul simple {:#x}, double {:#x} | noyaux {}",
            cl.text(id, info::NAME), text(0x102C), text(0x102D), text(0x102F), cl.number::<c_uint>(id, 0x1002),
            number(0x101F) >> 20, cl.number::<c_uint>(id, info::HOST_UNIFIED_MEMORY) == 0,
            cl.number::<usize>(id, 0x1004), number(info::SINGLE_FP_CONFIG), number(0x1032), text(0x103D),
        )
    };
    all.iter().map(one).collect()
}

/// Une erreur d'OpenCL, et ce qu'on faisait.
fn check(code: c_int, what: &str) -> Result<(), String> {
    if code == 0 { Ok(()) } else { Err(format!("OpenCL: error {code} ({what})")) }
}

/// Les nombres dont on fait des tables, les mêmes ici et sur la puce.
pub trait Number: Copy {}
impl Number for f32 {}
impl Number for u32 {}

/// Une puce graphique, avec sa file d'ordres.
pub struct Device {
    cl: Functions,
    id: Handle,
    context: Handle,
    queue: Handle,
}

// SAFETY : la norme veut que toutes les fonctions puissent s'appeler de plusieurs fils à la fois, sauf
// clSetKernelArg sur un même noyau ; un `Kernel` ne se prête donc qu'en exclusivité (&mut).
unsafe impl Send for Device {}
unsafe impl Sync for Device {}

impl Device {
    /// Une puce graphique de cette machine : celle de rang `index`, dans l'ordre où OpenCL les donne. Sans
    /// rang, c'est de préférence une carte qui a sa propre mémoire, et donc ses propres watts.
    pub fn open(index: Option<usize>) -> Result<Device, String> {
        let cl = Functions::load().ok_or("no OpenCL driver")?;
        let all = cl.graphics_devices();
        let own_memory = |&&id: &&Handle| cl.number::<c_uint>(id, info::HOST_UNIFIED_MEMORY) == 0;
        let id = match index {
            Some(i) => *all.get(i).ok_or_else(|| {
                let names = all.iter().enumerate().map(|(i, &id)| format!("{i} is the {}", cl.text(id, info::NAME)));
                format!("no device {i} ({})", if all.is_empty() { "no GPU".into() } else { names.collect::<Vec<_>>().join(", ") })
            })?,
            None => *all.iter().find(own_memory).or(all.first()).ok_or("no GPU with an OpenCL driver")?,
        };
        // L'arithmétique doit être exacte : multiplication-addition en un seul arrondi, division et racine au
        // plus proche.
        const EXACT: u64 = 1 << 5 | 1 << 7;
        if cl.number::<u64>(id, info::SINGLE_FP_CONFIG) & EXACT != EXACT {
            return Err(format!("the arithmetic of the {} is not exact enough", cl.text(id, info::NAME)));
        }
        let mut error = 0;
        // SAFETY : une puce de la liste.
        let context = unsafe { (cl.clCreateContext)(null(), 1, &id, null(), null_mut(), &mut error) };
        check(error, "context")?;
        // SAFETY : la puce de ce contexte.
        let profiling = if tracing() { 2 } else { 0 };
        let queue = unsafe { (cl.clCreateCommandQueue)(context, id, profiling, &mut error) };
        check(error, "queue").inspect_err(|_| {
            // SAFETY : plus rien ne s'en sert.
            unsafe { (cl.clReleaseContext)(context) };
        })?;
        Ok(Device { cl, id, context, queue })
    }

    /// Le nom de la puce.
    pub fn name(&self) -> String {
        self.cl.text(self.id, info::NAME)
    }

    pub fn build(self: &Arc<Self>, source: &str, options: &str) -> Result<Program, String> {
        const LOG: c_uint = 0x1183;
        let options = CString::new(options).map_err(|e| e.to_string())?;
        let mut error = 0;
        // SAFETY : la source est donnée avec sa longueur, et le journal reçoit la taille de son tampon.
        unsafe {
            let (text, length) = (source.as_ptr().cast::<c_char>(), source.len());
            let id = (self.cl.clCreateProgramWithSource)(self.context, 1, &text, &length, &mut error);
            check(error, "program")?;
            let program = Program { device: self.clone(), id };
            if (self.cl.clBuildProgram)(id, 1, &self.id, options.as_ptr(), null(), null_mut()) != 0 {
                let mut log = vec![0u8; 65536];
                (self.cl.clGetProgramBuildInfo)(id, self.id, LOG, log.len(), log.as_mut_ptr().cast(), null_mut());
                let log = String::from_utf8_lossy(&log);
                return Err(format!("OpenCL: {}", log.trim_end_matches('\0').trim()));
            }
            Ok(program)
        }
    }

    /// Un tampon de `size` octets dans la mémoire de la puce.
    pub fn buffer(self: &Arc<Self>, size: usize) -> Result<Buffer, String> {
        const READ_WRITE: u64 = 1;
        let mut error = 0;
        // SAFETY : aucun pointeur vers nos données.
        let id = unsafe { (self.cl.clCreateBuffer)(self.context, READ_WRITE, size, null_mut(), &mut error) };
        check(error, "buffer")?;
        Ok(Buffer { device: self.clone(), id })
    }

    /// `size` octets de notre mémoire, où la puce peut lire et écrire d'elle-même.
    ///
    /// D'ordinaire le système déplace la mémoire à sa guise, et le pilote doit d'abord la faire tenir en place, à
    /// chaque image. Celle-ci l'est une fois pour toutes : l'envoi coûte deux fois moins au processeur.
    pub fn pinned(self: &Arc<Self>, size: usize) -> Result<Pinned, String> {
        const READ_WRITE_HOST: u64 = 1 | 16;
        const READ_WRITE: u64 = 1 | 2;
        let mut error = 0;
        // SAFETY : aucun pointeur vers nos données.
        let id = unsafe { (self.cl.clCreateBuffer)(self.context, READ_WRITE_HOST, size, null_mut(), &mut error) };
        check(error, "pinned buffer")?;
        let buffer = Buffer { device: self.clone(), id };
        // SAFETY : on demande tout le tampon, et l'appel ne rend la main qu'une fois sa mémoire en place.
        let data = unsafe {
            (self.cl.clEnqueueMapBuffer)(self.queue, id, 1, READ_WRITE, 0, size, 0, null(), null_mut(), &mut error)
        };
        check(error, "map")?;
        Ok(Pinned { buffer, data: data.cast(), size })
    }

    /// Un tampon qui commence par une copie de `data`, et que la puce ne fait que lire.
    pub fn constants<T: Number>(self: &Arc<Self>, data: &[T]) -> Result<Buffer, String> {
        const READ_ONLY_COPY: u64 = 4 | 32;
        let mut error = 0;
        // SAFETY : la puce prend sa copie avant que l'appel ne rende la main.
        let id = unsafe {
            let from = data.as_ptr().cast_mut().cast();
            (self.cl.clCreateBuffer)(self.context, READ_ONLY_COPY, size_of_val(data), from, &mut error)
        };
        check(error, "constants")?;
        Ok(Buffer { device: self.clone(), id })
    }

    /// Envoie les ordres en attente. Sans cela, la puce peut ne pas commencer.
    pub fn flush(&self) -> Result<(), String> {
        // SAFETY : la file existe.
        check(unsafe { (self.cl.clFlush)(self.queue) }, "flush")
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY : la norme diffère leur fin jusqu'à celle des derniers ordres.
        unsafe {
            (self.cl.clReleaseCommandQueue)(self.queue);
            (self.cl.clReleaseContext)(self.context);
        }
    }
}

pub struct Program {
    device: Arc<Device>,
    id: Handle,
}

// SAFETY : voir `Device`.
unsafe impl Send for Program {}
unsafe impl Sync for Program {}

impl Program {
    pub fn kernel(&self, name: &CStr) -> Result<Kernel, String> {
        let mut error = 0;
        // SAFETY : un nom terminé par un zéro.
        let id = unsafe { (self.device.cl.clCreateKernel)(self.id, name.as_ptr(), &mut error) };
        check(error, "kernel")?;
        Ok(Kernel { device: self.device.clone(), id })
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // SAFETY : nos noyaux en gardent ce qu'il leur faut.
        unsafe { (self.device.cl.clReleaseProgram)(self.id) };
    }
}

/// Un tampon dans la mémoire de la puce.
pub struct Buffer {
    device: Arc<Device>,
    id: Handle,
}

// SAFETY : voir `Device`.
unsafe impl Send for Buffer {}
unsafe impl Sync for Buffer {}

impl Buffer {
    /// Y écrit `data`, sans attendre.
    ///
    /// # Safety
    /// `data` doit rester en place, sans changer, jusqu'à la fin de l'ordre.
    pub unsafe fn write(&self, data: &[u8]) -> Result<Event, String> {
        let cl = &self.device.cl;
        let mut id = null_mut();
        // SAFETY : garanti par l'appelant.
        let code = unsafe {
            (cl.clEnqueueWriteBuffer)(self.device.queue, self.id, 0, 0, data.len(), data.as_ptr().cast(), 0, null(), &mut id)
        };
        check(code, "write")?;
        Ok(Event { device: self.device.clone(), id })
    }

    /// Le recopie dans `data`, sans attendre.
    ///
    /// # Safety
    /// On ne touche pas à `data` avant la fin de cet ordre.
    pub unsafe fn read(&self, data: &mut [u8]) -> Result<Event, String> {
        let cl = &self.device.cl;
        let mut id = null_mut();
        // SAFETY : garanti par l'appelant.
        let code = unsafe {
            (cl.clEnqueueReadBuffer)(self.device.queue, self.id, 0, 0, data.len(), data.as_mut_ptr().cast(), 0, null(), &mut id)
        };
        check(code, "read")?;
        Ok(Event { device: self.device.clone(), id })
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY : la norme diffère la fin du tampon jusqu'à celle des ordres qui s'en servent.
        unsafe { (self.device.cl.clReleaseMemObject)(self.id) };
    }
}

/// Des octets de notre mémoire, qui restent en place (`Device::pinned`).
pub struct Pinned {
    buffer: Buffer,
    data: *mut u8,
    size: usize,
}

// SAFETY : c'est de la mémoire ordinaire, et elle vit autant que son tampon.
unsafe impl Send for Pinned {}

impl Deref for Pinned {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY : le pilote a donné `size` octets, qui ne sont rendus qu'à la fin.
        unsafe { from_raw_parts(self.data, self.size) }
    }
}

impl DerefMut for Pinned {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY : de même, et ils ne sont qu'à nous.
        unsafe { from_raw_parts_mut(self.data, self.size) }
    }
}

impl Drop for Pinned {
    fn drop(&mut self) {
        let device = &self.buffer.device;
        // SAFETY : plus personne ne lit ces octets chez nous, et la puce, qui prend ses ordres un par un, n'y
        // touchera plus quand elle en viendra à celui-ci.
        unsafe { (device.cl.clEnqueueUnmapMemObject)(device.queue, self.buffer.id, self.data.cast(), 0, null(), null_mut()) };
    }
}

/// Un argument de noyau.
pub enum Arg<'a> {
    Buffer(&'a Buffer),
    Int(i32),
}

pub struct Kernel {
    device: Arc<Device>,
    id: Handle,
}

// SAFETY : voir `Device`.
unsafe impl Send for Kernel {}

impl Kernel {
    /// Le met dans la file : `size` calculs à partir de `start`, par groupes de `group`.
    pub fn enqueue(&mut self, args: &[Arg], start: &[usize], size: &[usize], group: &[usize]) -> Result<Event, String> {
        assert!(start.len() == size.len() && group.len() == size.len());
        let cl = &self.device.cl;
        for (i, arg) in args.iter().enumerate() {
            // SAFETY : la puce lit l'argument pendant l'appel, avec la taille de son type.
            let code = unsafe {
                match arg {
                    Arg::Buffer(b) => (cl.clSetKernelArg)(self.id, i as c_uint, size_of::<Handle>(), (&raw const b.id).cast()),
                    Arg::Int(v) => (cl.clSetKernelArg)(self.id, i as c_uint, 4, std::ptr::from_ref(v).cast()),
                }
            };
            check(code, "argument")?;
        }
        let mut id = null_mut();
        // SAFETY : trois tableaux de même longueur.
        let code = unsafe {
            let (start, size_, group) = (start.as_ptr(), size.as_ptr(), group.as_ptr());
            (cl.clEnqueueNDRangeKernel)(self.device.queue, self.id, size.len() as c_uint, start, size_, group, 0, null(), &mut id)
        };
        check(code, "launch")?;
        Ok(Event { device: self.device.clone(), id })
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        // SAFETY : la norme diffère sa fin jusqu'à celle de ses calculs.
        unsafe { (self.device.cl.clReleaseKernel)(self.id) };
    }
}

/// La fin d'un ordre.
pub struct Event {
    device: Arc<Device>,
    id: Handle,
}

// SAFETY : voir `Device`.
unsafe impl Send for Event {}

impl Event {
    pub fn is_over(&self) -> Result<bool, String> {
        const STATUS: c_uint = 0x11D3;
        let mut status: c_int = 0;
        // SAFETY : un entier, de la taille annoncée.
        let code =
            unsafe { (self.device.cl.clGetEventInfo)(self.id, STATUS, 4, (&raw mut status).cast(), null_mut()) };
        check(code, "event")?;
        // Zéro à la fin, et moins de zéro si l'ordre a échoué.
        check(status.min(0), "calculation")?;
        Ok(status == 0)
    }
}

impl Event {
    /// Essai : où en est l'ordre (3 en file, 2 remis à la puce, 1 en cours, 0 fini).
    pub fn status(&self) -> i32 {
        let mut status: c_int = 99;
        // SAFETY : un entier, de la taille annoncée.
        unsafe { (self.device.cl.clGetEventInfo)(self.id, 0x11D3, 4, (&raw mut status).cast(), null_mut()) };
        status
    }

    /// Essai : combien de microsecondes l'ordre a duré.
    pub fn micros(&self) -> u64 {
        let (mut start, mut end) = (0u64, 0u64);
        // SAFETY : deux entiers, de la taille annoncée.
        unsafe {
            (self.device.cl.clGetEventProfilingInfo)(self.id, 0x1282, 8, (&raw mut start).cast(), null_mut());
            (self.device.cl.clGetEventProfilingInfo)(self.id, 0x1283, 8, (&raw mut end).cast(), null_mut());
        }
        end.saturating_sub(start) / 1000
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY : l'ordre lui-même va à son terme.
        unsafe { (self.device.cl.clReleaseEvent)(self.id) };
    }
}
