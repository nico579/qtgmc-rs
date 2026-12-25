//! Où passe le temps : celui que chaque étape met à calculer ses résultats, sans compter celui des
//! étapes qu'elle interroge. C'est son temps propre, le même que donne `vspipe --filter-time`.
//!
//! La variable d'environnement QTGMC_PROFILE le fait relever ; il est cumulé sur tous les fils.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::Location;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static ENABLED: AtomicBool = AtomicBool::new(false);

/// La ligne qui a créé une étape, ou rien pour le temps passé à attendre un autre fil.
type Site = Option<&'static Location<'static>>;

/// Pour chacune, combien de résultats, et combien de secondes.
static TIMES: Mutex<BTreeMap<Site, (u64, f64)>> = Mutex::new(BTreeMap::new());

thread_local! {
    /// Pour chaque calcul en cours sur ce fil, le temps passé dans les étapes qu'il a interrogées.
    static ELSEWHERE: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
}

pub fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

pub(super) fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Le résultat que garde `place`, calculé s'il le faut, et le temps que cela a pris noté.
pub(super) fn timed<'a, T>(
    site: &'static Location<'static>,
    place: &'a OnceLock<T>,
    compute: impl FnOnce() -> T,
) -> &'a T {
    let started = Instant::now();
    let mut computed = false;
    let result = place.get_or_init(|| {
        computed = true;
        ELSEWHERE.with_borrow_mut(|elsewhere| elsewhere.push(0.0));
        let started = Instant::now();
        let result = compute();
        let elsewhere = ELSEWHERE.with_borrow_mut(Vec::pop).unwrap_or(0.0);
        record(Some(site), started.elapsed().as_secs_f64() - elsewhere);
        result
    });
    let elapsed = started.elapsed().as_secs_f64();
    if !computed && elapsed > 1e-4 {
        record(None, elapsed);
    }
    // Pour l'étape qui a demandé ce résultat, c'est du temps passé ailleurs.
    ELSEWHERE.with_borrow_mut(|elsewhere| {
        if let Some(elsewhere) = elsewhere.last_mut() {
            *elsewhere += elapsed;
        }
    });
    result
}

fn record(site: Site, secs: f64) {
    let mut times = TIMES.lock().unwrap();
    let (count, total) = times.entry(site).or_default();
    *count += 1;
    *total += secs;
}

/// Le relevé, de l'étape la plus coûteuse à la moins coûteuse, si on l'a demandé.
pub fn report() -> Option<String> {
    if !enabled() {
        return None;
    }
    let mut times: Vec<(Site, (u64, f64))> = TIMES.lock().unwrap().iter().map(|(&site, &t)| (site, t)).collect();
    times.sort_by(|(_, (_, a)), (_, (_, b))| b.total_cmp(a));
    let total: f64 = times.iter().map(|(_, (_, secs))| secs).sum();
    let mut report = format!("time spent in each stage itself, {total:.2} s in all:\n");
    for (site, (count, secs)) in times {
        let name = site.map_or("(waiting for another thread)".into(), |s| format!("{}:{}", s.file(), s.line()));
        report += &format!("{secs:6.2} s {:5.1} %  {count:5} frames  {name}\n", 100.0 * secs / total);
    }
    Some(report)
}
