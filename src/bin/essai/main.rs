//! Essai de `opencl=True` sur une autre machine : compare les octets de chaque puce graphique à ceux du
//! processeur, mesure ce qu'elle fait gagner, et écrit le tout dans compte-rendu.txt, à côté du programme.
//!
//! À côté doivent se trouver match.y4m, et deux programmes : qtgmc-0.3.0, celui de la release, que l'on juge ;
//! et qtgmc, bavard et réglable, qui aide à comprendre (l'un et l'autre en .exe sous Windows).

mod recherche;
mod second;
mod variantes;

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// L'empreinte de match.y4m désentrelacé avec les réglages de base, relevée sur le PC de développement.
const EXPECTED: u64 = 0x838eb0d97f90db01;

/// Le programme que tout le monde télécharge.
const PUBLISHED: &str = "qtgmc-0.3.0";
/// Celui de la branche d'essai.
const TALKATIVE: &str = "qtgmc";

struct Bench {
    folder: PathBuf,
    /// Le film à désentrelacer.
    film: PathBuf,
    report: File,
    /// Les secondes accordées à un calcul. Un pilote qui se bloque ne doit pas bloquer l'essai.
    patience: f64,
}

#[derive(Clone)]
struct Case {
    name: String,
    program: &'static str,
    env: Vec<(&'static str, String)>,
    args: Vec<String>,
}

struct Run {
    seconds: f64,
    print: u64,
    notes: String,
}

impl Bench {
    fn say(&mut self, line: &str) {
        println!("{line}");
        let _ = writeln!(self.report, "{line}");
        let _ = self.report.flush();
    }

    /// Lance qtgmc sur les `frames` premières images. L'empreinte des octets n'est prise que si `print`.
    fn run(&self, case: &Case, frames: usize, more: &[&str], print: bool) -> Result<Run, String> {
        let mut command = Command::new(self.folder.join(format!("{}{}", case.program, std::env::consts::EXE_SUFFIX)));
        for (name, _) in std::env::vars().filter(|(n, _)| n.starts_with("QTGMC") || n.starts_with("RAYON")) {
            command.env_remove(name);
        }
        command.arg(&self.film).args(["-", "--frames", &frames.to_string()]);
        command.args(more).args(&case.args).envs(case.env.iter().map(|(key, value)| (key, value)));
        command.stdout(if print { Stdio::piped() } else { Stdio::null() }).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|e| format!("{} ne se lance pas : {e}", case.program))?;
        // Chacune de ses deux sorties est lue par un fil, pour que celui-ci puisse surveiller l'heure.
        let images = child.stdout.take().map(|images| thread::spawn(move || fingerprint(images)));
        let mut errors = child.stderr.take().unwrap();
        let notes = thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = errors.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).trim().to_string()
        });
        let status = wait(&mut child, self.patience);
        let notes = notes.join().unwrap_or_default();
        let hash = images.map_or(0, |t| t.join().unwrap_or(0));
        let Some(status) = status else {
            return Err(format!("plus de réponse après {:.0} s, je l'ai arrêté. {notes}", self.patience));
        };
        let seconds = notes.split(" frames in ").nth(1).and_then(|t| t.split(' ').next()?.parse().ok());
        match seconds {
            Some(seconds) if status.success() => Ok(Run { seconds, print: hash, notes }),
            _ => Err(format!("{} s'est arrêté : {notes}", case.program)),
        }
    }

    /// Désentrelace le match avec une carte, et dit si les octets sont ceux du processeur. Faux si la carte n'a
    /// pas servi, ou s'est trompée.
    fn judge(&mut self, case: &Case, want: &Run) -> bool {
        let run = match self.run(case, 300, &[], true) {
            Ok(run) => run,
            Err(e) => {
                self.say(&format!("{} : {e}", case.name));
                return false;
            }
        };
        let (refused, same) = (run.notes.contains("the processor"), run.print == want.print);
        let verdict = if same { "mêmes octets" } else { "OCTETS DIFFÉRENTS" };
        self.say(&format!("{} : {verdict}{}", case.name, if refused { ", mais le processeur a tout fait" } else { "" }));
        self.say(&format!("    {}", run.notes.replace('\n', "\n    ")));
        same && !refused
    }

    /// Millisecondes par image en vitesse de croisière : un passage long moins un court, chaque cas à son tour.
    fn speeds(&mut self, cases: &[Case], rounds: usize, (long, short): (usize, usize), more: &[&str]) {
        let mut all = vec![Vec::new(); cases.len()];
        let mut notes = vec![String::new(); cases.len()];
        for round in 0..rounds {
            let order: Vec<usize> = if round % 2 == 0 { (0..cases.len()).collect() } else { (0..cases.len()).rev().collect() };
            for i in order {
                print!("  tour {}, {}...        \r", round + 1, cases[i].name);
                let _ = std::io::stdout().flush();
                // Une carte qui ne servait pas s'est endormie. Son réveil prend des secondes, qu'il ne faut pas
                // compter au passage court : on l'éveille d'abord.
                if cases[i].args.iter().any(|a| a == "opencl=True") {
                    let _ = self.run(&cases[i], 10, more, false);
                }
                match (self.run(&cases[i], short, more, false), self.run(&cases[i], long, more, false)) {
                    (Ok(a), Ok(b)) => {
                        all[i].push(1000.0 * (b.seconds - a.seconds) / (2 * (long - short)) as f64);
                        notes[i] = b.notes.lines().filter(|l| l.starts_with("trace")).collect();
                    }
                    (Err(e), _) | (_, Err(e)) => notes[i] = e,
                }
            }
        }
        let median = |v: &Vec<f64>| {
            let mut v = v.clone();
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
        };
        let base = median(&all[0]);
        for (i, case) in cases.iter().enumerate() {
            let ms = median(&all[i]);
            let each: Vec<String> = all[i].iter().map(|x| format!("{x:.2}")).collect();
            self.say(&format!("{:34} {ms:6.2} ms par image, {:6.1} images/s, x{:.2}   ({})", case.name, 1000.0 / ms, base / ms, each.join(" ")));
            if !notes[i].is_empty() {
                self.say(&format!("    {}", notes[i]));
            }
        }
    }
}

/// L'empreinte de ce qui sort d'un tube.
fn fingerprint(mut images: impl Read) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    let mut buffer = vec![0u8; 1 << 20];
    let mut held = 0;
    loop {
        let n = images.read(&mut buffer[held..]).unwrap_or(0);
        held += n;
        let whole = if n == 0 { held } else { held / 8 * 8 };
        for word in buffer[..whole].chunks(8) {
            let mut eight = [0u8; 8];
            eight[..word.len()].copy_from_slice(word);
            hash = (hash ^ u64::from_le_bytes(eight)).wrapping_mul(0x100000001b3);
            hash ^= hash >> 29;
        }
        buffer.copy_within(whole..held, 0);
        held -= whole;
        if n == 0 {
            return hash;
        }
    }
}

/// Attend la fin d'un programme, ou l'arrête au bout de `patience` secondes.
fn wait(child: &mut Child, patience: f64) -> Option<ExitStatus> {
    let start = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        if start.elapsed().as_secs_f64() > patience {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// Se relance soi-même pour une question à un pilote, et rend ce qu'il a eu le temps d'en dire.
fn ask_self(args: &[&str], patience: f64) -> String {
    let command = Command::new(std::env::current_exe().unwrap()).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn();
    let Ok(mut child) = command else { return "ne se lance pas".into() };
    let mut errors = child.stderr.take().unwrap();
    let said = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = errors.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).trim_end().to_string()
    });
    let over = wait(&mut child, patience);
    let said = said.join().unwrap_or_default();
    match over {
        None => format!("{said}\n    plus de réponse après {patience:.0} s, je l'ai arrêté"),
        Some(status) if !status.success() => format!("{said}\n    fin anormale : {status}"),
        Some(_) => said,
    }
}

/// Le même film, `times` fois de suite.
fn lengthen(film: &Path, to: &Path, times: usize) -> std::io::Result<()> {
    let bytes = std::fs::read(film)?;
    let header = bytes.iter().position(|&b| b == b'\n').map_or(0, |i| i + 1);
    let mut file = File::create(to)?;
    file.write_all(&bytes[..header])?;
    (0..times).try_for_each(|_| file.write_all(&bytes[header..]))
}

/// Ce que répond une commande du système, ou rien.
fn ask(program: &str, args: &[&str]) -> String {
    let out = Command::new(program).args(args).stderr(Stdio::null()).output();
    out.map_or(String::new(), |o| String::from_utf8_lossy(&o.stdout).split_whitespace().collect::<Vec<_>>().join(" "))
}

fn machine() -> String {
    let (cpu, power) = match std::env::consts::OS {
        "windows" => {
            let key = r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0";
            let cpu = ask("reg", &["query", key, "/v", "ProcessorNameString"]);
            let power = ask("powershell", &["-NoProfile", "-Command", "(Get-CimInstance Win32_Battery).BatteryStatus"]);
            (cpu.rsplit("REG_SZ").next().unwrap_or("").trim().to_string(), format!("batterie : {power} (2 = sur secteur)"))
        }
        "macos" => (ask("sysctl", &["-n", "machdep.cpu.brand_string"]), ask("pmset", &["-g", "batt"])),
        _ => (ask("sh", &["-c", "grep -m1 'model name' /proc/cpuinfo"]), String::new()),
    };
    let threads = std::thread::available_parallelism().map_or(0, usize::from);
    format!("{} {}, {cpu}, {threads} fils ; {power}", std::env::consts::OS, std::env::consts::ARCH)
}

fn case(program: &'static str, name: &str, env: &[(&'static str, &str)], args: &[&str]) -> Case {
    Case { name: name.into(), program, env: env.iter().map(|(key, value)| (*key, value.to_string())).collect(), args: args.iter().map(|a| a.to_string()).collect() }
}

fn essay(folder: &Path) -> Result<(), String> {
    let report = File::create(folder.join("compte-rendu.txt")).map_err(|e| format!("compte-rendu.txt : {e}"))?;
    let mut bench = Bench { folder: folder.into(), film: folder.join("match.y4m"), report, patience: 900.0 };
    bench.say(&format!("Essai de {PUBLISHED} avec la carte graphique"));
    bench.say(&machine());
    let devices = ask_self(&["--cartes"], 60.0);
    let devices: Vec<&str> = devices.lines().collect();
    for (i, device) in devices.iter().enumerate() {
        bench.say(&format!("carte {i} : {device}"));
    }

    bench.say("\n1. Les octets");
    let alone = case(PUBLISHED, "processeur seul", &[], &[]);
    let first = bench.run(&alone, 300, &[], true)?;
    let verdict = if first.print == EXPECTED { "ceux attendus" } else { "PAS CEUX ATTENDUS" };
    bench.say(&format!("processeur seul : {:016x}, {verdict}, en {:.1} s", first.print, first.seconds));
    bench.patience = 60.0 + 10.0 * first.seconds;
    if let Some(short) = std::env::var("ESSAI_PATIENCE").ok().and_then(|v| v.parse().ok()) {
        bench.patience = short;
    }
    let wait = ("QTGMC_GPU_WAIT", "1");
    let chosen = case(PUBLISHED, "carte choisie par le programme", &[wait], &["opencl=True"]);
    bench.judge(&chosen, &first);
    let (mut cards, mut failed) = (Vec::new(), Vec::new());
    for i in 0..devices.len() {
        let device = format!("device={i}");
        let card = case(PUBLISHED, &format!("carte {i}"), &[wait], &["opencl=True", &device]);
        let talkative = [wait, ("QTGMC_GPU_TRACE", "1")];
        let talkative = case(TALKATIVE, &format!("carte {i}, programme bavard"), &talkative, &["opencl=True", &device]);
        // Le programme bavard passe un examen plus facile : s'il réussit seul, le compte rendu dira sur quoi.
        let (good, understood) = (bench.judge(&card, &first), bench.judge(&talkative, &first));
        if good && understood {
            cards.push((card, talkative));
        } else {
            failed.push(i);
        }
    }
    for i in failed {
        bench.say(&format!("\nCe que la carte {i} sait faire"));
        for name in variantes::ALL {
            let said = ask_self(&["--variante", name, &i.to_string()], 60.0);
            bench.say(&format!("  {name}\n{said}"));
        }
    }
    for preset in ["Placebo", "Very Slow", "Medium", "Fast", "Faster"] {
        let preset = format!("Preset={preset}");
        let want = bench.run(&alone, 20, &[&preset], true)?.print;
        for (card, _) in &cards {
            let verdict = match bench.run(card, 20, &[&preset], true) {
                Ok(run) if run.print != want => "OCTETS DIFFÉRENTS".into(),
                Ok(run) if run.notes.contains("the processor") => format!("mêmes octets, mais le processeur a tout fait : {}", run.notes),
                Ok(_) => "mêmes octets".into(),
                Err(e) => e,
            };
            bench.say(&format!("{preset}, {} : {verdict}", card.name));
        }
    }

    // Sur une machine rapide, le match passe trop vite pour qu'on le chronomètre bien : on le met bout à bout.
    let mut lengths = (300, 60);
    let long_film = std::env::temp_dir().join("essai-qtgmc-match.y4m");
    let quick = first.seconds < 4.0 || std::env::var_os("ESSAI_LONG").is_some();
    if quick && lengthen(&bench.film, &long_film, 4).is_ok() {
        bench.film = long_film.clone();
        lengths = (1200, 120);
    }

    let mut cases = vec![alone.clone()];
    for (card, talkative) in &cards {
        cases.push(card.clone());
        cases.push(talkative.clone());
        let more = (std::thread::available_parallelism().map_or(4, usize::from) + 2).to_string();
        let variants = [
            ("mémoire ordinaire", "QTGMC_GPU_PINNED", "0"),
            ("groupes de 32", "QTGMC_GPU_GROUP", "32"),
            ("groupes de 128", "QTGMC_GPU_GROUP", "128"),
            ("sommes de 100 µs", "QTGMC_GPU_NAP", "100"),
            ("deux fils de plus", "RAYON_NUM_THREADS", &more),
        ];
        for (name, key, value) in variants {
            let mut variant = talkative.clone();
            variant.name = format!("{}, {name}", card.name);
            variant.env.push((key, value.to_string()));
            cases.push(variant);
        }
    }
    bench.say("\n2. La vitesse de toute la chaîne");
    bench.speeds(&cases, 3, lengths, &[]);
    bench.say("\n3. Celle du seul réseau (NNEDI3)");
    bench.speeds(&cases, 3, lengths, &["--stage", "edi"]);

    bench.say("\n4. La borne : la chaîne quand NNEDI3 est donné, déjà calculé");
    let given = std::env::temp_dir().join("essai-qtgmc-edi.y4m");
    let made = Command::new(folder.join(format!("{PUBLISHED}{}", std::env::consts::EXE_SUFFIX)))
        .arg(&bench.film).arg(&given).args(["--stage", "edi", "-y"]).stderr(Stdio::null()).status();
    if made.is_ok_and(|s| s.success()) {
        let bound = case(PUBLISHED, "NNEDI3 donné", &[], &[&format!("EdiExt={}", given.display())]);
        let mut cases = vec![alone, bound];
        cases.extend(cards.into_iter().map(|(card, _)| card));
        bench.speeds(&cases, 3, lengths, &[]);
    }
    let _ = std::fs::remove_file(&given);
    let _ = std::fs::remove_file(&long_film);
    bench.say("\nFini.");
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--cartes"] => return qtgmc::opencl::describe().iter().for_each(|card| eprintln!("{card}")),
        ["--variante", name, card] => return variantes::tell(name, card.parse().ok()),
        ["--recherche", film, card, variant, flights, rounds] => {
            let flights: Vec<usize> = flights.split(',').filter_map(|n| n.parse().ok()).collect();
            return recherche::tell(Path::new(film), card.parse().ok(), variant, &flights, rounds.parse().unwrap());
        }
        _ => (),
    }
    let exe = std::env::current_exe().expect("où suis-je ?");
    let folder = exe.parent().expect("un dossier");
    // Le même programme, sous un autre nom, fait le second passage.
    let second = exe.file_stem().is_some_and(|name| name == "essai-2");
    let (how_long, name) = if second { ("Une vingtaine de minutes", "compte-rendu-2.txt") } else { ("Une dizaine de minutes", "compte-rendu.txt") };
    println!("{how_long} de calcul. Ne te sers pas de l'ordinateur pendant ce temps, et laisse-le sur secteur.\n");
    match if second { second::essay(folder) } else { essay(folder) } {
        Ok(()) => println!("\nLe compte rendu est dans {name}, à côté du programme."),
        Err(e) => {
            println!("\nL'essai s'est arrêté : {e}");
            let _ = File::options().append(true).open(folder.join(name)).map(|mut f| writeln!(f, "ARRÊT : {e}"));
        }
    }
    println!("Appuie sur Entrée pour fermer.");
    let _ = std::io::stdin().read_line(&mut String::new());
}
