//! NNEDI3 sur la puce graphique, à côté du processeur (`opencl=True`).
//!
//! Sur une vidéo nette, le réseau fait la moitié du travail de QTGMC, et c'est ce qu'une puce graphique
//! aime : la même suite de multiplications et d'additions, pour des dizaines de milliers de pixels qui ne
//! se doivent rien. On le lui confie donc, pendant que le processeur fait le reste. Le fil qui attend une
//! image de la puce dort, et laisse aux autres sa part d'énergie : dans un portable, les deux vivent sur les
//! mêmes watts.
//!
//! Les noyaux (`kernels.cl`) refont les calculs du code de base, et doivent rendre ses octets. On ne les
//! croit pas sur parole : avant de servir, la puce passe un examen (`Engine::examine`). Si elle y échoue, si
//! elle manque, ou si elle faillit en route, le processeur fait tout, comme sans elle.

use super::predict::Network;
use super::rows::MARGIN;
use super::screen::{New, Screener};
use super::{Nnedi3, Params};
use crate::opencl::{Arg, Buffer, Device, Event, Kernel, Pinned, tracing};
use crate::plane::{Frame, Plane, nearest};
use crate::simd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Essai : un nombre donné par l'environnement.
fn setting(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// Essai : les images mises en route.
static LAUNCHED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Essai : où passe le temps, en microsecondes.
pub mod trace {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    pub const NAMES: [&str; 9] = ["remplir", "lancer", "attendre", "relire", "| carte : envoi", "tri", "reseau", "retour", "regards"];
    pub static TIMES: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
    pub static IMAGES: AtomicU64 = AtomicU64::new(0);
    pub static HARD: AtomicU64 = AtomicU64::new(0);
    pub static ALL: AtomicU64 = AtomicU64::new(0);

    pub fn add(i: usize, micros: u64) {
        TIMES[i].fetch_add(micros, Relaxed);
    }

    pub fn report() -> Option<String> {
        let images = IMAGES.load(Relaxed);
        if images == 0 || !crate::opencl::tracing() {
            return None;
        }
        let one = |(n, t): (&&str, &AtomicU64)| format!("{n} {:.2}", t.load(Relaxed) as f64 / images as f64 / 1000.0);
        let (hard, all) = (HARD.load(Relaxed), ALL.load(Relaxed));
        let hard = format!("{} pixels a deviner par image, {:.1} %", hard / images, 100.0 * hard as f64 / all as f64);
        Some(format!("trace ({images} images, ms par image) : {} ; {hard}", NAMES.iter().zip(&TIMES).map(one).collect::<Vec<_>>().join(", ")))
    }
}

/// Essai : notre côté d'un tampon, en mémoire ordinaire ou épinglée.
enum Host {
    Plain(Vec<u8>),
    Pinned(Pinned),
}

impl std::ops::Deref for Host {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Host::Plain(v) => v,
            Host::Pinned(p) => p,
        }
    }
}

impl std::ops::DerefMut for Host {
    fn deref_mut(&mut self) -> &mut [u8] {
        match self {
            Host::Plain(v) => v,
            Host::Pinned(p) => p,
        }
    }
}

/// Au bout de tant de sommes, une dizaine de secondes, on se passe d'une puce qui ne répond plus.
const PATIENCE: usize = 10_000;

/// La puce, réglée pour un `Params`.
pub struct Gpu {
    /// Rien, tant qu'elle se prépare.
    engine: OnceLock<Engine>,
    failed: AtomicBool,
}

impl Gpu {
    /// La puce de rang `device` (`Device::open`), réglée pour `params` : la même à chaque appel, car un flux
    /// construit sa chaîne deux fois.
    ///
    /// Elle se prépare à part. Il faut deux secondes pour compiler les noyaux, et le processeur commence
    /// sans attendre, puisque les octets sont les mêmes.
    pub fn shared(params: &Params, device: Option<usize>) -> Arc<Gpu> {
        static ALL: Mutex<Vec<(Params, Option<usize>, Arc<Gpu>)>> = Mutex::new(Vec::new());
        let mut all = lock(&ALL);
        if let Some((.., gpu)) = all.iter().find(|(p, d, _)| (p, *d) == (params, device)) {
            return gpu.clone();
        }
        let gpu = Arc::new(Gpu { engine: OnceLock::new(), failed: AtomicBool::new(false) });
        all.push((*params, device, gpu.clone()));
        let (params, prepared) = (*params, gpu.clone());
        let prepare = move || {
            let clock = Instant::now();
            let device = Device::open(device)?;
            if tracing() {
                eprintln!("etape : carte ouverte en {:.2} s", clock.elapsed().as_secs_f64());
            }
            Engine::new(&params, device)
        };
        let preparation = thread::spawn(move || match prepare() {
            Ok(engine) => {
                eprintln!("qtgmc: NNEDI3 runs on the {}", engine.name);
                let _ = prepared.engine.set(engine);
            }
            Err(e) => eprintln!("qtgmc: opencl=True: {e}; the processor does all the work"),
        });
        // Pour les essais, où la puce doit faire toutes les images.
        if std::env::var_os("QTGMC_GPU_WAIT").is_some() {
            let _ = preparation.join();
        }
        gpu
    }

    /// L'image d'une trame, ses plans `planes` doublés, ou rien si la puce ne peut pas s'en charger.
    pub fn bob(&self, image: &Frame, parity: usize, planes: &[usize]) -> Option<Frame> {
        let engine = self.engine.get().filter(|_| !self.failed.load(Ordering::Relaxed))?;
        let bobbed = engine.bob(image, parity, planes).inspect_err(|e| {
            if !self.failed.swap(true, Ordering::Relaxed) {
                eprintln!("qtgmc: {e}; the processor goes on alone");
            }
        });
        bobbed.ok()
    }
}

/// Un fil qui a paniqué ne laisse rien ici à moitié fait.
fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Engine {
    name: String,
    /// Un seul fil à la fois parle à la puce : à plusieurs, ils se gêneraient dans le pilote.
    chip: Mutex<Chip>,
}

/// La puce, avec ses deux noyaux et les poids des réseaux.
struct Chip {
    device: Arc<Device>,
    screen: Kernel,
    predict: Kernel,
    first: Buffer,
    last: Buffer,
    weights: Buffer,
    biases: Buffer,
    group: usize,
    pinned: bool,
    estimates: Buffer,
    /// Les places libres. Il s'en crée autant qu'il y a d'images en cours.
    free: Vec<Slot>,
}

impl Engine {
    fn new(params: &Params, device: Device) -> Result<Engine, String> {
        let nnedi3 = Nnedi3::new(params)?;
        let predictor = &nnedi3.predictor;
        let (Screener::New(screener), 8 | 16) = (&nnedi3.screener, predictor.w) else {
            return Err("no GPU version for these NNEDI3 settings".into());
        };
        let estimates = simd::estimate_tables().ok_or("the approximate inverses of this processor are unknown")?;
        let device = Arc::new(device);
        let options = format!(
            "-cl-fp32-correctly-rounded-divide-sqrt -DCOLUMNS={} -DROWS={} -DNETWORKS={} -DBLOCKS={} -DMARGIN={MARGIN}",
            predictor.w,
            predictor.h,
            predictor.networks.len(),
            predictor.networks[0].bias.len() / 32,
        );
        let clock = Instant::now();
        let program = device.build(include_str!("kernels.cl"), &options)?;
        if tracing() {
            eprintln!("etape : compile en {:.2} s", clock.elapsed().as_secs_f64());
        }
        let (first, last) = screener_tables(screener);
        let (weights, biases) = predictor_tables(&predictor.networks);
        let chip = Chip {
            screen: program.kernel(c"screen")?,
            predict: program.kernel(c"predict")?,
            first: device.constants(&first)?,
            last: device.constants(&last)?,
            weights: device.constants(&weights)?,
            biases: device.constants(&biases)?,
            group: setting("QTGMC_GPU_GROUP", 64),
            pinned: setting("QTGMC_GPU_PINNED", 1) == 1,
            estimates: device.constants(&estimates)?,
            free: Vec::new(),
            device,
        };
        let engine = Engine { name: chip.device.name(), chip: Mutex::new(chip) };
        if tracing() {
            eprintln!("etape : noyaux et tables a {:.2} s", clock.elapsed().as_secs_f64());
        }
        engine.examine(&nnedi3)?;
        if tracing() {
            eprintln!("etape : examen reussi a {:.2} s", clock.elapsed().as_secs_f64());
        }
        Ok(engine)
    }

    /// L'examen d'entrée : une image de bords obliques, sous du grain, que la puce et le processeur doublent
    /// chacun de son côté.
    fn examine(&self, nnedi3: &Nnedi3) -> Result<(), String> {
        let plane = Plane::from_rows(256, 64, |y, row| {
            for (x, v) in row.iter_mut().enumerate() {
                let edge = if (x + 2 * y) % 23 < 11 { 180 } else { 40 };
                *v = edge + ((x * x + 31 * x * y + 17 * y * y) / 8 % 32) as u8;
            }
        });
        let image = Frame { planes: vec![plane] };
        for parity in 0..2 {
            if self.bob(&image, parity, &[0])? != image.map_planes(|_, p| nnedi3.bob_plane(p, parity)) {
                return Err(format!("the {} does not get the same pixels as the processor", self.name));
            }
        }
        Ok(())
    }

    /// Porte une image à la puce, attend et la rapporte.
    fn bob(&self, image: &Frame, parity: usize, planes: &[usize]) -> Result<Frame, String> {
        let wanted: Vec<&Plane> = planes.iter().filter_map(|&i| image.planes.get(i)).collect();
        let nap = Duration::from_micros(setting("QTGMC_GPU_NAP", 300) as u64);
        let mut clock = Instant::now();
        let mut lap = || std::mem::replace(&mut clock, Instant::now()).elapsed().as_micros() as u64;
        let mut slot = lock(&self.chip).slot(&wanted)?;
        slot.fill(&wanted, parity);
        trace::add(0, lap());
        let mut orders = lock(&self.chip).launch(&mut slot)?;
        let end = orders.pop().unwrap();
        trace::add(1, lap());
        // Les attentes d'OpenCL ne dorment pas : le pilote d'Intel y tourne en rond, et prendrait aux autres
        // calculs un fil entier du processeur.
        let mut naps = 0;
        while !lock(&self.chip).is_over(&end)? {
            trace::add(8, 1000);
            if naps == PATIENCE {
                let states: Vec<i32> = orders.iter().map(Event::status).collect();
                return Err(format!("the {} does not answer ; ordres : {states:?}, fin : {}", self.name, end.status()));
            }
            naps += 1;
            thread::sleep(nap);
        }
        trace::add(2, lap());
        if tracing() {
            let count = orders.len();
            trace::add(4, orders[..2].iter().map(Event::micros).sum());
            trace::add(5, orders[2..count - 1].iter().map(Event::micros).sum());
            trace::add(6, orders[count - 1].micros());
            trace::add(7, end.micros());
            trace::IMAGES.fetch_add(1, Ordering::Relaxed);
            let mut hard = [0u8; 8];
            // SAFETY : on attend la fin de l'ordre aussitôt.
            let read = unsafe { slot.counts.read(&mut hard)? };
            lock(&self.chip).device.flush()?;
            while !read.is_over()? {
                thread::sleep(nap);
            }
            trace::HARD.fetch_add(u32::from_le_bytes([hard[0], hard[1], hard[2], hard[3]]).into(), Ordering::Relaxed);
            trace::ALL.fetch_add(slot.pixels as u64, Ordering::Relaxed);
        }
        let bobbed = image.map_planes(|i, p| match planes.iter().position(|&k| k == i) {
            Some(rank) => slot.read(rank, p, parity),
            None => p.clone(),
        });
        trace::add(3, lap());
        lock(&self.chip).free.push(slot);
        Ok(bobbed)
    }
}

/// Les poids du trieur, dans l'ordre où son noyau les lit : ceux de la première couche par demi-lignes, puis
/// ceux des verdicts, un nombre par pixel.
fn screener_tables(s: &New) -> (Vec<f32>, Vec<f32>) {
    let mut first = Vec::new();
    for half in [0, 8] {
        for row in 0..4 {
            for neuron in &s.first {
                first.extend(&neuron[16 * row + half..][..8]);
            }
        }
    }
    let mut last: Vec<f32> = (0..4).flat_map(|n| s.last.iter().map(move |pixel| pixel[n])).collect();
    last.extend(&s.last_bias);
    last.extend(&s.first_bias);
    (first, last)
}

/// Les poids et les biais du prédicteur, par blocs de seize paires de neurones : pour chaque pixel de la
/// fenêtre, seize crédits puis seize propositions.
fn predictor_tables(networks: &[Network]) -> (Vec<f32>, Vec<f32>) {
    let (mut weights, mut biases) = (Vec::new(), Vec::new());
    for network in networks {
        let neurons = network.bias.len();
        for block in (0..neurons / 2).step_by(16) {
            let take = |row: &[f32], to: &mut Vec<f32>| {
                to.extend(&row[block..][..16]);
                to.extend(&row[neurons / 2 + block..][..16]);
            };
            network.weights.chunks_exact(neurons).for_each(|row| take(row, &mut weights));
            take(&network.bias, &mut biases);
        }
    }
    (weights, biases)
}

/// Où se trouve un plan, dans le tableau qui réunit ceux d'une image.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    w: usize,
    /// Ses lignes absentes.
    missing: usize,
    top: usize,
}

/// De quoi calculer une image : les tampons de la puce, et les nôtres.
struct Slot {
    places: Vec<Place>,
    pitch: usize,
    pixels: usize,
    input: Buffer,
    output: Buffer,
    hard: Buffer,
    counts: Buffer,
    given: Host,
    guessed: Host,
}

impl Chip {
    /// Une place pour ces plans : une libre, ou une neuve.
    fn slot(&mut self, planes: &[&Plane]) -> Result<Slot, String> {
        let mut top = 0;
        let places = planes.iter().map(|p| {
            let place = Place { w: p.w, missing: p.h / 2, top };
            top += place.missing + 5;
            place
        });
        let places: Vec<Place> = places.collect();
        if let Some(slot) = self.free.pop_if(|slot| slot.places == places) {
            return Ok(slot);
        }
        let pitch = places.iter().map(|p| p.w).max().unwrap_or(0) + 2 * MARGIN;
        // Les noyaux notent la place d'un pixel sur deux fois seize bits.
        if pitch.max(top) > u16::MAX.into() {
            return Err("the image is too large for the GPU".into());
        }
        let pixels: usize = places.iter().map(|p| p.w * p.missing).sum();
        let host = || match self.pinned {
            true => self.device.pinned(pitch * top).map(Host::Pinned),
            false => Ok(Host::Plain(vec![0; pitch * top])),
        };
        Ok(Slot {
            input: self.device.buffer(pitch * top)?,
            output: self.device.buffer(pitch * top)?,
            hard: self.device.buffer(4 * pixels)?,
            counts: self.device.buffer(8)?,
            given: host()?,
            guessed: host()?,
            places,
            pitch,
            pixels,
        })
    }

    fn is_over(&self, end: &Event) -> Result<bool, String> {
        // Essai : une puce qui se trompe, ou qui se tait, à partir d'une certaine image.
        let images = LAUNCHED.load(Ordering::Relaxed);
        if images > setting("QTGMC_GPU_FAIL", usize::MAX) {
            return Err("OpenCL: error -5 (calculation)".into());
        }
        if images > setting("QTGMC_GPU_DEAF", usize::MAX) {
            return Ok(false);
        }
        end.is_over()
    }

    /// Met une image en route. Jusqu'à la fin, la puce lit et écrit d'elle-même dans `slot`.
    fn launch(&mut self, slot: &mut Slot) -> Result<Vec<Event>, String> {
        let mut orders = Vec::new();
        let group = self.group;
        LAUNCHED.fetch_add(1, Ordering::Relaxed);
        static ZEROS: [u8; 8] = [0; 8];
        let pitch = slot.pitch as i32;
        // SAFETY : `bob` garde `slot` jusqu'à la fin ; s'il y renonce, le pilote ne rend cette mémoire
        // qu'après son dernier ordre.
        unsafe {
            orders.push(slot.input.write(&slot.given)?);
            orders.push(slot.counts.write(&ZEROS)?);
        }
        for place in &slot.places {
            let args = [
                Arg::Buffer(&slot.input),
                Arg::Int(place.w as i32),
                Arg::Buffer(&self.first),
                Arg::Buffer(&self.last),
                Arg::Buffer(&self.estimates),
                Arg::Buffer(&slot.output),
                Arg::Int(pitch),
                Arg::Buffer(&slot.hard),
                Arg::Buffer(&slot.counts),
            ];
            // Un fil juge quatre pixels.
            let size = [place.w.div_ceil(4).next_multiple_of(group), place.missing];
            orders.push(self.screen.enqueue(&args, &[0, place.top], &size, &[group, 1])?);
        }
        let args = [
            Arg::Buffer(&slot.input),
            Arg::Buffer(&slot.hard),
            Arg::Buffer(&slot.counts),
            Arg::Buffer(&self.weights),
            Arg::Buffer(&self.biases),
            Arg::Buffer(&self.estimates),
            Arg::Buffer(&slot.output),
            Arg::Int(pitch),
        ];
        // On ne sait pas encore combien de pixels sont à deviner : un fil pour chacun, ceux de trop rentrent.
        orders.push(self.predict.enqueue(&args, &[0], &[slot.pixels.next_multiple_of(group)], &[group])?);
        // SAFETY : on ne lit `guessed` qu'à la fin.
        orders.push(unsafe { slot.output.read(&mut slot.guessed)? });
        self.device.flush()?;
        Ok(orders)
    }
}

impl Slot {
    /// Les lignes relevées autour de chaque ligne absente, prolongées comme dans `rows`.
    fn fill(&mut self, planes: &[&Plane], parity: usize) {
        for (p, place) in planes.iter().zip(&self.places) {
            for i in 0..place.missing + 5 {
                let line = nearest(i as isize - 2 - parity as isize, place.missing);
                let from = p.row(2 * line + parity);
                let to = &mut self.given[(place.top + i) * self.pitch..][..self.pitch];
                let (left, right) = to.split_at_mut(MARGIN);
                let (middle, right) = right.split_at_mut(from.len());
                left.fill(from[0]);
                middle.copy_from_slice(from);
                right.fill(from[from.len() - 1]);
            }
        }
    }

    /// Le plan de ce rang, ses lignes relevées et ses lignes devinées.
    fn read(&self, rank: usize, given: &Plane, parity: usize) -> Plane {
        let place = self.places[rank];
        Plane::from_rows(given.w, given.h, |y, row| {
            let guessed = &self.guessed[(place.top + y / 2) * self.pitch..][..given.w];
            row.copy_from_slice(if y % 2 == parity { given.row(y) } else { guessed });
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Lcg;

    /// La puce et le processeur donnent les mêmes octets, avec les réseaux des préréglages et quelques
    /// autres, sur des plans de toutes tailles. Sans puce qui convienne, il n'y a rien à comparer.
    #[test]
    fn gpu_and_processor_agree() {
        let mut draws = Lcg(12345);
        for (nsize, nns, qual, pscrn) in [(1, 1, 1, 2), (1, 2, 1, 2), (5, 1, 1, 2), (5, 0, 1, 3), (4, 0, 1, 2), (0, 3, 2, 4)] {
            let params = Params { nsize, nns, qual, pscrn };
            let Ok(device) = Device::open(None) else { return };
            eprintln!("{params:?} : {}", device.name());
            let gpu = Engine::new(&params, device).unwrap();
            let nnedi3 = Nnedi3::new(&params).unwrap();
            for (w, h) in [(720usize, 64usize), (64, 32), (61, 18), (6, 8), (3, 4), (353, 288)] {
                // Trois plans, chacun d'un contraste à lui, jusqu'aux aplats presque unis.
                let sizes = [(w, h, 32), (w.div_ceil(2), h, 3), (w.div_ceil(2), h / 4 * 2, 200)];
                let planes = sizes.map(|(w, h, grain)| {
                    Plane::from_rows(w, h, |y, row| {
                        for (x, v) in row.iter_mut().enumerate() {
                            let edge = if (x + 2 * y) % 23 < 11 { 50 } else { 40 };
                            *v = edge + draws.below(grain) as u8;
                        }
                    })
                });
                let image = Frame { planes: planes.to_vec() };
                for parity in 0..2 {
                    let got = gpu.bob(&image, parity, &[0, 1, 2]).unwrap();
                    assert!(got == image.map_planes(|_, p| nnedi3.bob_plane(p, parity)), "{params:?}, {w}x{h}, parité {parity}");
                    assert!(got != image);
                }
            }
        }
    }
}
