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
//!
//! L'examen la chronomètre aussi : trop lente pour aider, elle est écartée de même.

use super::predict::Network;
use super::rows::MARGIN;
use super::screen::{New, Screener};
use super::{Nnedi3, Params};
use crate::opencl::{Arg, Buffer, Device, Event, Kernel, Pinned};
use crate::pixel::Depth;
use crate::plane::{Frame, Plane, nearest};
use crate::simd;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Combien de fils travaillent en groupe : les puces mènent les leurs par rangs de huit à soixante-quatre.
const GROUP: usize = 64;

/// Le temps d'un somme, entre deux regards sur la puce.
const NAP: Duration = Duration::from_micros(300);

/// Au bout de tant de sommes, une dizaine de secondes, on se passe d'une puce qui ne répond plus.
const PATIENCE: usize = 10_000;

/// La puce, réglée pour un `Params`.
pub struct Gpu {
    params: Params,
    device: Option<usize>,
    /// Rien, tant qu'elle se prépare.
    engine: OnceLock<Engine>,
    /// Les images qu'elle a en main.
    under_way: AtomicUsize,
    failed: AtomicBool,
}

impl Gpu {
    /// La puce de rang `device` (`Device::open`), réglée pour `params` : la même à chaque appel, car un flux
    /// construit sa chaîne deux fois.
    ///
    /// Elle se prépare à part. Il faut une seconde ou deux pour compiler les noyaux, et le processeur commence
    /// sans attendre, puisque les octets sont les mêmes.
    pub fn shared(params: &Params, device: Option<usize>) -> Arc<Gpu> {
        static ALL: Mutex<Vec<Arc<Gpu>>> = Mutex::new(Vec::new());
        let mut all = lock(&ALL);
        if let Some(gpu) = all.iter().find(|gpu| (&gpu.params, gpu.device) == (params, device)) {
            return gpu.clone();
        }
        // Pour les essais, où la puce doit faire toutes les images.
        let alone = std::env::var_os("QTGMC_GPU_WAIT").is_some();
        let gpu = Arc::new(Gpu {
            params: *params,
            device,
            engine: OnceLock::new(),
            under_way: AtomicUsize::new(0),
            failed: AtomicBool::new(false),
        });
        all.push(gpu.clone());
        let prepared = gpu.clone();
        let preparation = thread::spawn(move || match prepared.prepare(alone) {
            Ok(engine) => {
                eprintln!("qtgmc: NNEDI3 runs on the {}", engine.name);
                let _ = prepared.engine.set(engine);
            }
            Err(e) => eprintln!("qtgmc: opencl=True: {e}; the processor does all the work"),
        });
        if alone {
            let _ = preparation.join();
        }
        gpu
    }

    fn prepare(&self, alone: bool) -> Result<Engine, String> {
        let mut engine = Engine::new(&self.params, Device::open(self.device)?)?;
        if alone {
            engine.room = usize::MAX;
        }
        // Le fil qui attend la puce ne calcule plus : si elle ne va pas deux fois plus vite que lui, il y perd ce
        // qu'elle lui épargne.
        if engine.room < 2 {
            return Err(format!("the {} is too slow to help this processor", engine.name));
        }
        Ok(engine)
    }

    /// L'image d'une trame, ses plans `planes` doublés, ou rien si la puce ne peut pas s'en charger, ou si ce fil a
    /// plus tôt fait de s'en charger lui-même.
    pub fn bob(&self, image: &Frame, parity: usize, planes: &[usize]) -> Option<Frame> {
        let engine = self.engine.get().filter(|_| !self.failed.load(Ordering::Relaxed))?;
        let one_more = |n| (n < engine.room).then_some(n + 1);
        self.under_way.try_update(Ordering::Relaxed, Ordering::Relaxed, one_more).ok()?;
        let bobbed = engine.bob(image, parity, planes).inspect_err(|e| {
            if !self.failed.swap(true, Ordering::Relaxed) {
                eprintln!("qtgmc: {e}; the processor goes on alone");
            }
        });
        self.under_way.fetch_sub(1, Ordering::Relaxed);
        bobbed.ok()
    }
}

/// Dit, une fois, qu'une vidéo de plus de 8 bits n'est pas pour la puce. Le contraste qu'elle calcule n'est juste que
/// pour des octets : au-delà, les carrés des pixels ne tiennent plus dans ses nombres.
pub fn decline() {
    static SAID: Once = Once::new();
    SAID.call_once(|| {
        eprintln!("qtgmc: opencl=True: only 8-bit video goes to the graphics card; the processor does all the work");
    });
}

/// Un fil qui a paniqué ne laisse rien ici à moitié fait.
fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Engine {
    name: String,
    /// Un seul fil à la fois parle à la puce : à plusieurs, ils se gêneraient dans le pilote.
    chip: Mutex<Chip>,
    /// Combien d'images elle fait pendant qu'un fil du processeur en fait une. On ne lui en donne pas davantage à la
    /// fois : le fil qui apporterait la suivante a plus tôt fait de la faire que de l'attendre.
    room: usize,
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
    estimates: Buffer,
    /// Les places libres. Il s'en crée autant qu'il y a d'images en cours.
    free: Vec<Slot>,
}

impl Engine {
    fn new(params: &Params, device: Device) -> Result<Engine, String> {
        let nnedi3 = Nnedi3::new(params, Depth::EIGHT)?;
        let predictor = &nnedi3.predictor;
        let (Screener::New(screener), 8 | 16) = (&nnedi3.screener, predictor.w) else {
            return Err("no GPU version for these NNEDI3 settings".into());
        };
        let estimates = simd::estimate_tables().ok_or("the approximate inverses of this processor are unknown")?;
        let device = Arc::new(device);
        let options = format!(
            "-DCOLUMNS={} -DROWS={} -DNETWORKS={} -DBLOCKS={} -DMARGIN={MARGIN}",
            predictor.w,
            predictor.h,
            predictor.networks.len(),
            predictor.networks[0].bias.len() / 32,
        );
        let program = device.build(include_str!("kernels.cl"), &options)?;
        let (first, last) = screener_tables(screener);
        let (weights, biases) = predictor_tables(&predictor.networks);
        let chip = Chip {
            screen: program.kernel(c"screen")?,
            predict: program.kernel(c"predict")?,
            first: device.constants(&first)?,
            last: device.constants(&last)?,
            weights: device.constants(&weights)?,
            biases: device.constants(&biases)?,
            estimates: device.constants(&estimates)?,
            free: Vec::new(),
            device,
        };
        let mut engine = Engine { name: chip.device.name(), chip: Mutex::new(chip), room: 0 };
        engine.room = engine.examine(&nnedi3)?;
        Ok(engine)
    }

    /// L'examen d'entrée : une image de bords obliques, sous du grain, que la puce et le processeur doublent
    /// chacun de son côté.
    ///
    /// Elle est aussi grande qu'une vraie, et a comme elle trois plans : une faute d'arrondi ne se voit que de
    /// loin en loin, et un pilote qui place mal le deuxième plan calcule fort bien le premier.
    ///
    /// On les chronomètre aussi, et l'on rend le nombre d'images que la puce fait pendant qu'un fil en fait une.
    fn examine(&self, nnedi3: &Nnedi3) -> Result<usize, String> {
        let mut draw = 1u32;
        let mut plane = |w, h| {
            Plane::from_rows(w, h, |y, row| {
                for (x, v) in row.iter_mut().enumerate() {
                    draw = draw.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    // Chaque carré a son contraste.
                    let grain = 1 + (x / 32 * 37 + y / 32 * 91) as u32 % 200;
                    let edge = if (x + 2 * y) % 23 < 11 { 50 } else { 0 };
                    *v = (edge + (draw >> 16) % grain) as u8;
                }
            })
        };
        let image = Frame { planes: vec![plane(720, 576), plane(357, 288), plane(357, 288)] };
        // De chacun on garde le meilleur temps : le reste est un retard qu'il doit aux autres fils, au travail.
        let (mut processor, mut chip) = (Duration::MAX, Duration::MAX);
        for parity in 0..2 {
            let begun = Instant::now();
            let known = image.map_planes(|_, p| nnedi3.bob_plane(p, parity));
            processor = processor.min(begun.elapsed());
            for _ in 0..3 {
                let begun = Instant::now();
                let guessed = self.bob(&image, parity, &[0, 1, 2])?;
                chip = chip.min(begun.elapsed());
                if guessed != known {
                    return Err(format!("the {} does not get the same pixels as the processor", self.name));
                }
            }
        }
        Ok((processor.as_secs_f64() / chip.as_secs_f64()) as usize)
    }

    /// Porte une image à la puce, attend et la rapporte.
    fn bob(&self, image: &Frame, parity: usize, planes: &[usize]) -> Result<Frame, String> {
        let wanted: Vec<&Plane> = planes.iter().filter_map(|&i| image.planes.get(i)).collect();
        let mut slot = lock(&self.chip).slot(&wanted)?;
        slot.fill(&wanted, parity);
        let orders = lock(&self.chip).launch(&mut slot)?;
        // Les attentes d'OpenCL ne dorment pas : le pilote d'Intel y tourne en rond, et prendrait aux autres
        // calculs un fil entier du processeur.
        let mut naps = 0;
        while !lock(&self.chip).is_over(&orders)? {
            if naps == PATIENCE {
                return Err(format!("the {} does not answer", self.name));
            }
            naps += 1;
            thread::sleep(NAP);
        }
        let bobbed = image.map_planes(|i, p| match planes.iter().position(|&k| k == i) {
            Some(rank) => slot.read(rank, p, parity),
            None => p.clone(),
        });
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
    given: Pinned,
    guessed: Pinned,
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
        Ok(Slot {
            input: self.device.buffer(pitch * top)?,
            output: self.device.buffer(pitch * top)?,
            hard: self.device.buffer(4 * pixels)?,
            counts: self.device.buffer(8)?,
            given: self.device.pinned(pitch * top)?,
            guessed: self.device.pinned(pitch * top)?,
            places,
            pitch,
            pixels,
        })
    }

    /// L'image est-elle finie ? Un seul ordre qui échoue la gâte, et le pilote est libre de poursuivre comme si de
    /// rien n'était : on les regarde tous, le dernier d'abord.
    fn is_over(&self, orders: &[Event]) -> Result<bool, String> {
        for order in orders.iter().rev() {
            if !order.is_over()? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Met une image en route, et rend les ordres à suivre. Jusqu'à la fin, la puce lit et écrit d'elle-même dans
    /// `slot`.
    fn launch(&mut self, slot: &mut Slot) -> Result<Vec<Event>, String> {
        static ZEROS: [u8; 8] = [0; 8];
        let pitch = slot.pitch as i32;
        let mut orders = Vec::new();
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
            let size = [place.w.div_ceil(4).next_multiple_of(GROUP), place.missing];
            orders.push(self.screen.enqueue(&args, &[0, place.top], &size, &[GROUP, 1])?);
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
        orders.push(self.predict.enqueue(&args, &[0], &[slot.pixels.next_multiple_of(GROUP)], &[GROUP])?);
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

    /// Quatre fils apportent leurs images ensemble à une puce qui n'en prend qu'une à la fois, comme si elle était
    /// lente. Elle en rend quelques-unes, avec les octets du processeur ; les autres, il les fera.
    #[test]
    fn a_slow_chip_takes_one_image_at_a_time() {
        let params = Params { nsize: 1, nns: 1, qual: 1, pscrn: 2 };
        let Ok(mut engine) = Device::open(None).and_then(|device| Engine::new(&params, device)) else { return };
        engine.room = 1;
        let (under_way, failed) = (AtomicUsize::new(0), AtomicBool::new(false));
        let gpu = Gpu { params, device: None, engine: engine.into(), under_way, failed };
        let (nnedi3, done) = (Nnedi3::new(&params, Depth::EIGHT).unwrap(), AtomicUsize::new(0));
        thread::scope(|threads| {
            for seed in 0..4 {
                let (gpu, nnedi3, done) = (&gpu, &nnedi3, &done);
                threads.spawn(move || {
                    let mut draws = Lcg(seed);
                    for _ in 0..20 {
                        let plane = Plane::from_rows(200, 64, |_, row| row.fill_with(|| draws.below(90) as u8));
                        let image = Frame { planes: vec![plane] };
                        let bobbed = image.map_planes(|_, p| nnedi3.bob_plane(p, 1));
                        assert!(gpu.under_way.load(Ordering::Relaxed) <= 1);
                        if let Some(by_chip) = gpu.bob(&image, 1, &[0]) {
                            assert!(by_chip == bobbed);
                            done.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                });
            }
        });
        assert!(done.into_inner() > 0);
        assert_eq!(gpu.under_way.into_inner(), 0);
    }

    /// La puce rend les quotients du processeur, même quand elle divise aussi mal que la norme le permet : on
    /// fausse exprès celui dont `divide` part, sauf zéro.
    #[test]
    fn quotients_are_rounded_to_nearest() {
        const START: &str = "float q = a / b;";
        const KERNEL: &str = "kernel void quotients(global const float *a, global const float *b, global float *q) {
            size_t i = get_global_id(0);
            q[i] = divide(a[i], b[i]);
        }";
        const COUNT: usize = 1 << 23;
        let Ok(device) = Device::open(None).map(Arc::new) else { return };
        let source = include_str!("kernels.cl");
        assert_eq!(source.matches(START).count(), 1);
        let mut kernels = [0, -3, 3].map(|error| {
            let start = format!("float q = as_float(as_int(a / b) + (a == 0.0f ? 0 : {error}));");
            let source = source.replace(START, &start) + KERNEL;
            let options = format!("-DCOLUMNS=16 -DROWS=6 -DNETWORKS=1 -DBLOCKS=1 -DMARGIN={MARGIN}");
            device.build(&source, &options).and_then(|program| program.kernel(c"quotients")).unwrap()
        });
        let mut draws = Lcg(7);
        // Toutes les mantisses y passent, de 1 à 2.
        let mantissa = |n: usize| f32::from_bits(0x3f80_0000 | n as u32);
        let mut any = |n: usize| {
            let size = f32::from_bits((87 + draws.below(80) as u32) << 23);
            mantissa(n) * if draws.below(2) == 0 { size } else { -size }
        };
        let some = |n: usize| (n * 2_654_435 + 12345) % COUNT;
        let sets: [Vec<(f32, f32)>; 3] = [
            // Chaque diviseur.
            (0..COUNT).map(|n| (any(some(n)), any(n).abs())).collect(),
            // Chaque dividende, avec le diviseur le plus difficile : que des uns.
            (0..COUNT).map(|n| (any(n), mantissa(COUNT - 1))).collect(),
            // Chaque moyenne d'une fenêtre.
            (0..COUNT).map(|n| ((n % (255 * 96 + 1)) as f32, [32.0, 48.0, 64.0, 96.0][n % 4])).collect(),
        ];
        for set in &sets {
            let (a, b): (Vec<f32>, Vec<f32>) = set.iter().copied().unzip();
            let (a, b) = (device.constants(&a).unwrap(), device.constants(&b).unwrap());
            for kernel in &mut kernels {
                let (q, mut got) = (device.buffer(4 * COUNT).unwrap(), vec![0u8; 4 * COUNT]);
                let args = [Arg::Buffer(&a), Arg::Buffer(&b), Arg::Buffer(&q)];
                let _launch = kernel.enqueue(&args, &[0], &[COUNT], &[64]).unwrap();
                // SAFETY : on attend la fin de la lecture avant de toucher à `got`.
                let read = unsafe { q.read(&mut got) }.unwrap();
                device.flush().unwrap();
                while !read.is_over().unwrap() {
                    thread::yield_now();
                }
                for (&(a, b), q) in set.iter().zip(got.chunks_exact(4)) {
                    let q = f32::from_ne_bytes(q.try_into().unwrap());
                    assert!(q == a / b, "{a:e} / {b:e} : {q:e} au lieu de {:e}", a / b);
                }
            }
        }
    }

    /// La puce et le processeur donnent les mêmes octets, avec les réseaux des préréglages et quelques
    /// autres, sur des plans de toutes tailles. Sans puce qui convienne, il n'y a rien à comparer.
    #[test]
    fn gpu_and_processor_agree() {
        let mut draws = Lcg(12345);
        let settings = [(1, 1, 1, 2), (1, 2, 1, 2), (5, 1, 1, 2), (5, 0, 1, 3), (4, 0, 1, 2), (0, 3, 2, 4)];
        for (nsize, nns, qual, pscrn) in settings {
            let params = Params { nsize, nns, qual, pscrn };
            let device = match Device::open(None) {
                Ok(device) => device,
                // Là où l'on sait qu'il y en a une, ne rien essayer serait un échec.
                Err(e) if std::env::var_os("QTGMC_GPU_WAIT").is_some() => panic!("{e}"),
                Err(_) => return,
            };
            eprintln!("{params:?} : {}", device.name());
            let gpu = Engine::new(&params, device).unwrap();
            let nnedi3 = Nnedi3::new(&params, Depth::EIGHT).unwrap();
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
                    let want = image.map_planes(|_, p| nnedi3.bob_plane(p, parity));
                    assert!(got == want, "{params:?}, {w}x{h}, parité {parity}");
                    assert!(got != image);
                }
            }
        }
    }
}
