//! Essai de `opencl=True` sur une autre machine : compare les octets de chaque puce graphique à ceux du
//! processeur, mesure ce qu'elle fait gagner, et écrit le tout dans compte-rendu.txt, à côté du programme.
//!
//! À côté doivent se trouver qtgmc (qtgmc.exe sous Windows) et match.y4m.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// L'empreinte de match.y4m désentrelacé avec les réglages de base, relevée sur le PC de développement.
const EXPECTED: u64 = 0x838eb0d97f90db01;

struct Bench {
    folder: PathBuf,
    report: File,
}

#[derive(Clone)]
struct Case {
    name: String,
    env: Vec<(&'static str, &'static str)>,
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
        let mut command = Command::new(self.folder.join(format!("qtgmc{}", std::env::consts::EXE_SUFFIX)));
        for (name, _) in std::env::vars().filter(|(n, _)| n.starts_with("QTGMC") || n.starts_with("RAYON")) {
            command.env_remove(name);
        }
        command.arg(self.folder.join("match.y4m")).args(["-", "--frames", &frames.to_string()]);
        command.args(more).args(&case.args).envs(case.env.iter().copied());
        command.stdout(if print { Stdio::piped() } else { Stdio::null() }).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|e| format!("qtgmc ne se lance pas : {e}"))?;
        let mut hash = 0xcbf29ce484222325u64;
        if let Some(mut images) = child.stdout.take() {
            let mut buffer = vec![0u8; 1 << 20];
            let mut held = 0;
            loop {
                let n = images.read(&mut buffer[held..]).map_err(|e| e.to_string())?;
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
                    break;
                }
            }
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        let notes = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let seconds = notes.split(" frames in ").nth(1).and_then(|t| t.split(' ').next()?.parse().ok());
        match seconds {
            Some(seconds) if out.status.success() => Ok(Run { seconds, print: hash, notes }),
            _ => Err(format!("qtgmc s'est arrêté : {notes}")),
        }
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

fn case(name: &str, env: &[(&'static str, &'static str)], args: &[&str]) -> Case {
    Case { name: name.into(), env: env.to_vec(), args: args.iter().map(|a| a.to_string()).collect() }
}

fn essay(folder: &Path) -> Result<(), String> {
    let report = File::create(folder.join("compte-rendu.txt")).map_err(|e| format!("compte-rendu.txt : {e}"))?;
    let mut bench = Bench { folder: folder.into(), report };
    bench.say(&format!("Essai de qtgmc {} avec la carte graphique", env!("CARGO_PKG_VERSION")));
    bench.say(&machine());
    let devices = qtgmc::opencl::describe();
    for (i, device) in devices.iter().enumerate() {
        bench.say(&format!("carte {i} : {device}"));
    }

    bench.say("\n1. Les octets");
    let alone = case("processeur seul", &[], &[]);
    let first = bench.run(&alone, 300, &[], true)?;
    let verdict = if first.print == EXPECTED { "ceux attendus" } else { "PAS CEUX ATTENDUS" };
    bench.say(&format!("processeur seul : {:016x}, {verdict}", first.print));
    let mut cards = Vec::new();
    for i in 0..devices.len() {
        let card = case(&format!("carte {i}"), &[("QTGMC_GPU_WAIT", "1"), ("QTGMC_GPU_TRACE", "1")], &["opencl=True", &format!("device={i}")]);
        let run = bench.run(&card, 300, &[], true)?;
        let refused = run.notes.contains("the processor");
        let verdict = if run.print == first.print { "mêmes octets" } else { "OCTETS DIFFÉRENTS" };
        bench.say(&format!("carte {i} : {verdict}{}", if refused { ", mais le processeur a tout fait" } else { "" }));
        bench.say(&format!("    {}", run.notes.replace('\n', "\n    ")));
        if !refused {
            cards.push(card);
        }
    }
    for preset in ["Placebo", "Very Slow", "Medium", "Fast", "Faster"] {
        let preset = format!("Preset={preset}");
        let want = bench.run(&alone, 20, &[&preset], true)?.print;
        for card in &cards {
            let run = bench.run(card, 20, &[&preset], true)?;
            let same = if run.print == want { "mêmes octets" } else { "OCTETS DIFFÉRENTS" };
            bench.say(&format!("{preset}, {} : {same}", card.name));
        }
    }

    let mut cases = vec![alone.clone()];
    for card in &cards {
        cases.push(card.clone());
        let variants = [
            ("mémoire épinglée", "QTGMC_GPU_PINNED", "1"),
            ("groupes de 32", "QTGMC_GPU_GROUP", "32"),
            ("groupes de 128", "QTGMC_GPU_GROUP", "128"),
            ("sommes de 100 µs", "QTGMC_GPU_NAP", "100"),
        ];
        for (name, key, value) in variants {
            let mut variant = card.clone();
            variant.name = format!("{}, {name}", card.name);
            variant.env.push((key, value));
            cases.push(variant);
        }
    }
    bench.say("\n2. La vitesse de toute la chaîne");
    bench.speeds(&cases, 3, (300, 60), &[]);
    bench.say("\n3. Celle du seul réseau (NNEDI3)");
    bench.speeds(&cases, 3, (300, 60), &["--stage", "edi"]);

    bench.say("\n4. La borne : la chaîne quand NNEDI3 est donné, déjà calculé");
    let given = std::env::temp_dir().join("essai-qtgmc-edi.y4m");
    let made = Command::new(folder.join(format!("qtgmc{}", std::env::consts::EXE_SUFFIX)))
        .arg(folder.join("match.y4m")).arg(&given).args(["--stage", "edi"]).stderr(Stdio::null()).status();
    if made.is_ok_and(|s| s.success()) {
        let bound = case("NNEDI3 donné", &[], &[&format!("EdiExt={}", given.display())]);
        let mut cases = vec![alone, bound];
        cases.extend(cards);
        bench.speeds(&cases, 3, (300, 60), &[]);
    }
    let _ = std::fs::remove_file(&given);
    bench.say("\nFini.");
    Ok(())
}

fn main() {
    let exe = std::env::current_exe().expect("où suis-je ?");
    let folder = exe.parent().expect("un dossier");
    println!("Quelques minutes de calcul. Ne te sers pas de l'ordinateur pendant ce temps, et laisse-le sur secteur.\n");
    match essay(folder) {
        Ok(()) => println!("\nLe compte rendu est dans compte-rendu.txt, à côté du programme."),
        Err(e) => {
            println!("\nL'essai s'est arrêté : {e}");
            let _ = File::options().append(true).open(folder.join("compte-rendu.txt")).map(|mut f| writeln!(f, "ARRÊT : {e}"));
        }
    }
    println!("Appuie sur Entrée pour fermer.");
    let _ = std::io::stdin().read_line(&mut String::new());
}
