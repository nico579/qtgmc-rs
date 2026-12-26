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
//! Puisque les octets sont les mêmes, chaque image va à celui des deux qui la rendra le plus tôt (`Pace`).

use super::predict::Network;
use super::rows::MARGIN;
use super::screen::{New, Screener};
use super::{Nnedi3, Params};
use crate::opencl::{Arg, Buffer, Device, Event, Kernel, Pinned};
use crate::plane::{Frame, Plane, nearest};
use crate::simd;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Combien de fils travaillent en groupe : les puces mènent les leurs par rangs de huit à soixante-quatre.
const GROUP: usize = 64;

/// Le temps d'un somme, entre deux regards sur la puce.
const NAP: Duration = Duration::from_micros(300);

/// Au bout de tant de sommes, une dizaine de secondes, on se passe d'une puce qui ne répond plus.
const PATIENCE: usize = 10_000;

/// Combien d'images le processeur fait de suite avant de réessayer, la première fois, une puce qu'il devance.
const RETRY: usize = 100;

/// La puce, réglée pour un `Params`.
pub struct Gpu {
    params: Params,
    device: Option<usize>,
    /// Rien, tant qu'elle se prépare.
    engine: OnceLock<Engine>,
    failed: AtomicBool,
    pace: Mutex<Pace>,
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
            failed: AtomicBool::new(false),
            pace: Mutex::new(Pace { alone, ..Pace::default() }),
        });
        all.push(gpu.clone());
        let prepared = gpu.clone();
        let preparation = thread::spawn(move || match prepared.prepare() {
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

    fn prepare(&self) -> Result<Engine, String> {
        Engine::new(&self.params, Device::open(self.device)?)
    }

    /// L'image d'une trame, ses plans `planes` doublés : par la puce, ou par `by_hand`, sur ce fil, quand c'est le
    /// plus court, ou quand la puce ne peut pas s'en charger.
    pub fn bob(&self, image: &Frame, parity: usize, planes: &[usize], by_hand: impl FnOnce() -> Frame) -> Frame {
        if let Some(engine) = self.engine.get().filter(|_| !self.failed.load(Ordering::Relaxed)) {
            // Pris dans le `if let`, le verrou serait tenu jusqu'au retour de la puce, et arrêterait tout.
            let ahead = lock(&self.pace).choose();
            if let Some(ahead) = ahead {
                let started = Instant::now();
                let bobbed = engine.bob(image, parity, planes);
                lock(&self.pace).chip_done(ahead, started.elapsed());
                match bobbed {
                    Ok(bobbed) => return bobbed,
                    Err(e) if !self.failed.swap(true, Ordering::Relaxed) => {
                        eprintln!("qtgmc: {e}; the processor goes on alone");
                    }
                    Err(_) => {}
                }
            } else if lock(&self.pace).gives_up() {
                eprintln!("qtgmc: the {} is slower than this processor, which does most of the work", engine.name);
            }
        }
        let started = Instant::now();
        let bobbed = by_hand();
        lock(&self.pace).processor_done(started.elapsed());
        bobbed
    }
}

/// Combien de temps une image retient le fil qui l'apporte, selon qu'il la fait lui-même ou qu'il attend la puce.
///
/// Cela dépend des deux machines, de la vidéo, et du moment, car un portable ralentit en chauffant : on le mesure
/// donc en chemin, au lieu de le prédire. L'image va où elle sera finie le plus tôt, comme les tâches de StarPU
/// (sa stratégie `dm`). Une puce rapide les prend ainsi presque toutes ; une puce lente, ce qu'elle peut en faire
/// sans retarder personne, ou rien.
#[derive(Default)]
struct Pace {
    /// La puce les fait toutes, si lente soit-elle.
    alone: bool,
    /// Les images qu'elle a en main.
    under_way: usize,
    /// Le temps que lui ont pris les huit dernières, en secondes.
    chip: VecDeque<f64>,
    /// Le temps d'une image au processeur : une moyenne, où la dernière compte pour un quart.
    processor: Option<f64>,
    /// Les images que le processeur a prises de suite.
    refused: usize,
    /// Les essais de la puce qui n'ont rien changé : chacun double l'attente avant le suivant.
    retries: usize,
    /// On a dit qu'elle ne servait guère.
    said: bool,
}

impl Pace {
    /// À qui va la prochaine image ? À la puce, derrière tant d'autres, ou au processeur s'il n'y a rien.
    fn choose(&mut self) -> Option<usize> {
        // Le fil qui attend la puce attend aussi son tour de revenir au processeur, parfois longtemps : ce
        // retard-là n'est pas d'elle, et son meilleur temps le laisse de côté.
        let chip = self.chip.iter().copied().reduce(f64::min);
        let sooner = match (chip, self.processor) {
            // L'image attendra derrière toutes celles qui y sont.
            (Some(chip), Some(processor)) => chip * (self.under_way + 1) as f64 <= processor,
            // Tant qu'on ne les a pas vus tous deux à l'œuvre, elle en a une, et lui les autres.
            _ => self.under_way == 0,
        };
        let again = self.refused >= RETRY << self.retries;
        if !(sooner || again || self.alone) {
            self.refused += 1;
            return None;
        }
        // Une puce lente retarde encore un peu les images qu'on lui donne à l'essai : on espace ces essais.
        self.retries = if sooner { 0 } else { (self.retries + 1).min(6) };
        self.refused = 0;
        self.under_way += 1;
        Some(self.under_way - 1)
    }

    /// La puce ne sert-elle décidément guère ? On ne le dit qu'une fois.
    fn gives_up(&mut self) -> bool {
        let now = self.refused == RETRY && !self.said;
        self.said |= now;
        now
    }

    /// La puce a rendu une image, qui en avait `ahead` devant elle.
    fn chip_done(&mut self, ahead: usize, took: Duration) {
        self.under_way -= 1;
        self.chip.push_back(took.as_secs_f64() / (ahead + 1) as f64);
        if self.chip.len() > 8 {
            self.chip.pop_front();
        }
    }

    fn processor_done(&mut self, took: Duration) {
        let last = took.as_secs_f64();
        self.processor = Some(self.processor.map_or(last, |mean| mean + (last - mean) / 4.0));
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
        let engine = Engine { name: chip.device.name(), chip: Mutex::new(chip) };
        engine.examine(&nnedi3)?;
        Ok(engine)
    }

    /// L'examen d'entrée : une image de bords obliques, sous du grain, que la puce et le processeur doublent
    /// chacun de son côté.
    ///
    /// Elle est aussi grande qu'une vraie, et a comme elle trois plans : une faute d'arrondi ne se voit que de
    /// loin en loin, et un pilote qui place mal le deuxième plan calcule fort bien le premier.
    fn examine(&self, nnedi3: &Nnedi3) -> Result<(), String> {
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
        for parity in 0..2 {
            if self.bob(&image, parity, &[0, 1, 2])? != image.map_planes(|_, p| nnedi3.bob_plane(p, parity)) {
                return Err(format!("the {} does not get the same pixels as the processor", self.name));
            }
        }
        Ok(())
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

    /// Les images que prend la puce sur mille, quand il en vient une toutes les `every` ms, et qu'il en faut `chip` à
    /// la puce, ou `processor` à un fil, pour en faire une.
    fn share(chip: f64, processor: f64, every: f64) -> usize {
        let ms = |t: f64| Duration::from_secs_f64(t / 1000.0);
        let (mut pace, mut now, mut free, mut sent) = (Pace::default(), 0.0, 0.0f64, Vec::new());
        let mut taken = 0;
        for _ in 0..1000 {
            now += every;
            sent.retain(|&(ahead, start, end)| {
                if end <= now {
                    pace.chip_done(ahead, ms(end - start));
                }
                end > now
            });
            match pace.choose() {
                Some(ahead) => {
                    free = free.max(now) + chip;
                    sent.push((ahead, now, free));
                    taken += 1;
                }
                None => pace.processor_done(ms(processor)),
            }
        }
        taken
    }

    /// Une puce rapide prend toutes les images ; une puce lente, quelques-unes, à l'essai ; entre les deux, elle
    /// en prend autant qu'elle peut, et le processeur le reste.
    #[test]
    fn each_image_goes_where_it_ends_first() {
        assert!(share(4.0, 30.0, 14.0) >= 995);
        assert!((1..10).contains(&share(60.0, 30.0, 14.0)));
        assert!((450..550).contains(&share(20.0, 30.0, 10.0)));
    }

    /// Une puce qu'un autre programme retenait revient en grâce au premier essai qui lui réussit.
    #[test]
    fn the_chip_gets_another_chance() {
        let ms = Duration::from_millis;
        let mut pace = Pace::default();
        assert_eq!(pace.choose(), Some(0));
        assert_eq!(pace.choose(), None);
        pace.processor_done(ms(30));
        pace.chip_done(0, ms(200));
        for _ in 1..RETRY {
            assert_eq!(pace.choose(), None);
        }
        assert!(pace.gives_up() && !pace.gives_up());
        assert_eq!(pace.choose(), Some(0));
        pace.chip_done(0, ms(5));
        assert_eq!(pace.choose(), Some(0));
    }

    /// Quatre fils apportent leurs images en même temps, comme dans un film. Qu'elles aillent à la puce ou au
    /// processeur, les octets sont les mêmes, et personne n'attend sans fin.
    #[test]
    fn threads_share_the_chip() {
        if Device::open(None).is_err() {
            return;
        }
        let params = Params { nsize: 1, nns: 1, qual: 1, pscrn: 2 };
        let (gpu, nnedi3) = (Gpu::shared(&params, None), Nnedi3::new(&params).unwrap());
        let begun = Instant::now();
        let served = || lock(&gpu.pace).chip.len() == 8;
        thread::scope(|threads| {
            for first in 0..4 {
                let (gpu, nnedi3) = (&gpu, &nnedi3);
                threads.spawn(move || {
                    let mut draws = Lcg(first);
                    while !served() && begun.elapsed() < Duration::from_secs(60) {
                        let plane = Plane::from_rows(200, 64, |_, row| row.fill_with(|| draws.below(90) as u8));
                        let image = Frame { planes: vec![plane] };
                        let by_hand = || image.map_planes(|_, p| nnedi3.bob_plane(p, 1));
                        assert!(gpu.bob(&image, 1, &[0], by_hand) == by_hand());
                    }
                });
            }
        });
        assert!(served());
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
                    let want = image.map_planes(|_, p| nnedi3.bob_plane(p, parity));
                    assert!(got == want, "{params:?}, {w}x{h}, parité {parity}");
                    assert!(got != image);
                }
            }
        }
    }
}
