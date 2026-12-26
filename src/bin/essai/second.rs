//! Le second passage. Le premier s'est laissé tromper par une carte qui s'endort, et a laissé une question :
//! pourquoi la chaîne, avec huit fils, gagne-t-elle si peu à se faire donner NNEDI3 ? On mesure ce que chaque
//! part gagne quand on ajoute des fils, où passe le temps, et ce que débite la mémoire.

use super::{Bench, Case, PUBLISHED, TALKATIVE, ask, ask_self, case, lengthen, machine};
use std::fs::File;
use std::hint::black_box;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Barrier;
use std::thread;
use std::time::{Duration, Instant};

const WAIT: (&str, &str) = ("QTGMC_GPU_WAIT", "1");

pub fn essay(folder: &Path) -> Result<(), String> {
    let report = File::create(folder.join("compte-rendu-2.txt")).map_err(|e| format!("compte-rendu-2.txt : {e}"))?;
    let film = folder.join("match.y4m");
    let mut bench = Bench { folder: folder.into(), film: film.clone(), report, patience: 900.0 };
    bench.say(&format!("Second essai de {PUBLISHED}"));
    bench.say(&machine());
    bench.say(&format!("mémoire : {}", memory()));
    let cards = ask_self(&["--cartes"], 60.0);
    let cards: Vec<&str> = cards.lines().collect();
    for (i, card) in cards.iter().enumerate() {
        bench.say(&format!("carte {i} : {card}"));
    }
    // Pour répéter l'essai sans attendre : un seul tour, et des films plus courts.
    let quick = std::env::var_os("ESSAI_RAPIDE").is_some();
    let (rounds, less, rest) = if quick { (1, 6, 3) } else { (3, 1, 40) };
    let logical = thread::available_parallelism().map_or(4, usize::from);
    let threads: Vec<usize> = (0..).map(|i| 1 << i).take_while(|&t| t <= logical).collect();
    let alone = case(PUBLISHED, "processeur seul", &[], &[]);
    let card = case(PUBLISHED, "avec la carte", &[WAIT], &["opencl=True"]);

    bench.say("\n1. Le réveil de la carte");
    let talkative = case(TALKATIVE, "bavard", &[WAIT, ("QTGMC_GPU_TRACE", "1")], &["opencl=True"]);
    for (name, case, rest) in [
        ("bavard, après un repos", &talkative, rest),
        ("bavard, aussitôt après", &talkative, 0),
        ("publié, après un repos", &card, rest),
        ("publié, aussitôt après", &card, 0),
    ] {
        thread::sleep(Duration::from_secs(rest));
        let start = Instant::now();
        let run = bench.run(case, 20, &[], false)?;
        bench.say(&format!("{name} : {:.2} s en tout", start.elapsed().as_secs_f64()));
        bench.say(&format!("    {}", run.notes.replace('\n', "\n    ")));
    }

    // Une vitesse ne se mesure bien que sur un film assez long : on met le match bout à bout.
    let long = std::env::temp_dir().join("essai-qtgmc-match.y4m");
    lengthen(&film, &long, 4).map_err(|e| format!("{} : {e}", long.display()))?;
    bench.film = long.clone();
    bench.say("\n2. La vitesse, carte éveillée");
    for preset in ["Slower", "Medium", "Faster"] {
        let mut cases = vec![alone.clone(), card.clone()];
        if preset == "Slower" && cards.len() > 1 {
            let other = |i: usize| case(PUBLISHED, &format!("avec la carte {i}"), &[WAIT], &["opencl=True", &format!("device={i}")]);
            cases.extend((0..cards.len()).map(other));
        }
        bench.say(&format!("Preset={preset}"));
        bench.speeds(&cases, rounds, (1200 / less, 120 / less), &[&format!("Preset={preset}")]);
    }

    bench.say("\n3. La cadence des cœurs pendant le calcul, en % de la cadence nominale");
    for &t in &threads {
        let load = with_threads(&alone, t);
        let clock = clock_during(&bench, &load, (200 * t).min(1200));
        bench.say(&format!("{t} fils : {clock}"));
    }

    bench.film = film.clone();
    bench.say("\n4. Ce que chaque part gagne avec des fils");
    let given = std::env::temp_dir().join("essai-qtgmc-edi.y4m");
    let made = Command::new(folder.join(format!("{PUBLISHED}{}", std::env::consts::EXE_SUFFIX)))
        .arg(&film).arg(&given).args(["--stage", "edi", "-y"]).stderr(Stdio::null()).status();
    if !made.is_ok_and(|s| s.success()) {
        return Err("NNEDI3 n'a pas pu être préparé".into());
    }
    let given_arg = format!("EdiExt={}", given.display());
    let parts = [
        ("NNEDI3 seul", case(PUBLISHED, "", &[], &["--stage", "edi"])),
        ("la chaîne entière", alone.clone()),
        ("la chaîne, NNEDI3 donné", case(PUBLISHED, "", &[], &[&given_arg])),
        ("la chaîne et la carte", card.clone()),
        // Ce qui resterait au processeur si la carte faisait tout ce qu'elle sait faire : chaque comparaison de
        // blocs attend la précédente, et cela, elle le fait mal.
        ("la seule recherche du mouvement", case(PUBLISHED, "", &[], &["--stage", "vectors"])),
    ];
    for (name, part) in &parts {
        bench.say(name);
        let cases: Vec<Case> = threads.iter().map(|&t| with_threads(part, t)).collect();
        bench.speeds(&cases, rounds, (240 / less, 40 / less), &[]);
    }

    bench.say("\n5. Combien d'images à la fois");
    for (name, part) in [("processeur seul", &alone), ("avec la carte", &card)] {
        let requests = |n: usize| {
            let mut case = part.clone();
            case.name = format!("{name}, {n} à la fois");
            case.args.extend(["--requests".into(), n.to_string()]);
            case
        };
        let cases: Vec<Case> = [2 * logical, logical, 3 * logical].map(requests).into();
        bench.speeds(&cases, rounds, (300 / less, 60 / less), &[]);
    }

    bench.say("\n6. Où passe le temps, selon les fils");
    for (name, part) in &parts[1..3] {
        for &t in &threads {
            let mut case = with_threads(part, t);
            case.env.push(("QTGMC_PROFILE", "1".into()));
            let notes = bench.run(&case, if t < 4 { 150 } else { 300 } / less, &[], false)?.notes;
            bench.say(&format!("{name}, {t} fils\n{notes}\n"));
        }
    }
    let _ = std::fs::remove_file(&given);
    let _ = std::fs::remove_file(&long);

    bench.say("\n7. Le débit de la mémoire, en Go par seconde");
    for &t in &threads {
        let (read, copied) = bandwidth(t);
        bench.say(&format!("{t} fils : {read:5.1} en lecture, {copied:5.1} en copie"));
    }

    bench.say("\n8. La recherche du mouvement, si la carte la faisait aussi");
    let film = film.to_string_lossy();
    let said = ask_self(&["--recherche", &film, "-", "", "1", "1"], 120.0);
    bench.say(&said);
    for (i, name) in cards.iter().enumerate() {
        // Deux façons de partager un bloc entre les fils, et l'instruction de NVIDIA qui compare quatre octets.
        let mut variants = vec!["BY_ROWS", ""];
        if name.contains("NVIDIA") {
            variants.extend(["FOUR_BYTES,BY_ROWS", "FOUR_BYTES"]);
        }
        for variant in variants {
            let (flights, rounds) = if quick { ("1,4", "2") } else { ("1,4,8,12,16,24,32,48,64", "5") };
            let said = ask_self(&["--recherche", &film, &i.to_string(), variant, flights, rounds], 180.0);
            bench.say(&format!("carte {i}, {}\n{said}", if variant.is_empty() { "par colonnes" } else { variant }));
        }
    }
    bench.say("\nFini.");
    Ok(())
}

fn with_threads(part: &Case, threads: usize) -> Case {
    let mut case = part.clone();
    case.name = format!("{threads} fils");
    case.env.push(("RAYON_NUM_THREADS", threads.to_string()));
    case
}

/// Les barrettes, leur taille et leur cadence.
fn memory() -> String {
    let each = "Get-CimInstance Win32_PhysicalMemory | ForEach-Object { '{0} : {1} Go a {2} MHz ;' -f \
                $_.DeviceLocator, ($_.Capacity / 1GB), $_.ConfiguredClockSpeed }";
    if cfg!(windows) { ask("powershell", &["-NoProfile", "-Command", each]) } else { String::new() }
}

/// Lance un calcul et, pendant qu'il va, demande trois fois à Windows la cadence des cœurs.
fn clock_during(bench: &Bench, load: &Case, frames: usize) -> String {
    let each = "1..3 | ForEach-Object { (Get-CimInstance Win32_PerfFormattedData_Counters_ProcessorInformation | \
                Where-Object Name -eq '_Total').PercentProcessorPerformance; Start-Sleep -Milliseconds 700 }";
    thread::scope(|scope| {
        let running = scope.spawn(|| bench.run(load, frames, &[], false));
        thread::sleep(Duration::from_secs(2));
        let clock = if cfg!(windows) { ask("powershell", &["-NoProfile", "-Command", each]) } else { String::new() };
        let still = !running.is_finished();
        let _ = running.join();
        if still { clock } else { format!("{clock} (le calcul était fini avant)") }
    })
}

/// Ce que `threads` fils lisent, puis copient ensemble. Chacun a son morceau, plus grand que tous les caches.
fn bandwidth(threads: usize) -> (f64, f64) {
    const WORDS: usize = 8 << 20;
    let start_together = Barrier::new(threads);
    let measure = |mut pass: Box<dyn FnMut() + '_>| {
        start_together.wait();
        let (start, mut passes) = (Instant::now(), 0);
        while start.elapsed() < Duration::from_secs(1) {
            pass();
            passes += 1;
        }
        (passes * WORDS * 8) as f64 / start.elapsed().as_secs_f64() / 1e9
    };
    let work = || {
        let source = vec![1u64; WORDS];
        let mut copy = vec![0u64; WORDS];
        let read = measure(Box::new(|| {
            black_box(black_box(&source).iter().fold(0u64, |sum, &v| sum.wrapping_add(v)));
        }));
        let copied = measure(Box::new(|| black_box(&mut copy).copy_from_slice(black_box(&source))));
        (read, copied)
    };
    thread::scope(|scope| {
        let all: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        all.into_iter().map(|t| t.join().unwrap()).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1))
    })
}
