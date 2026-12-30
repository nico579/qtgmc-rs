//! Les images de havsfunc, vérifiées sans lui.
//!
//! Quatre petits films entrelacés sont dessinés ici, toujours les mêmes : deux de 8 bits, un de 10 et un
//! de 16. Le programme les désentrelace de toutes les façons que liste tools/cases/images.txt, et
//! l'empreinte de chaque sortie doit être celle que porte la ligne. Ces lignes ont été jugées par
//! tools/compare_havsfunc.py, sur les mêmes films, contre havsfunc r33 : une machine qui retrouve les
//! empreintes rend les images de havsfunc.
//!
//! Les films restent dans target/tmp, à la disposition de cet outil. On peut aussi juger un programme déjà
//! compilé, celui d'une release par exemple, en le nommant dans la variable QTGMC.

#[path = "../src/test_util.rs"]
#[allow(dead_code)]
mod test_util;

use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use test_util::{Fnv, Lcg};

const CASES: &str = include_str!("../tools/cases/images.txt");

struct Film {
    name: &'static str,
    /// Ce qu'il dit de lui-même : l'ordre de ses trames, s'il le dit, et son format.
    header: &'static str,
    size: (i32, i32),
    /// Combien de fois la chroma est moins large, et moins haute.
    chroma: (i32, i32),
    /// Les premières colonnes, blanches. FFT3DFilter ne rend deux fois la même image que si le bord gauche
    /// est uni (voir docs/debruiteurs.md).
    white: i32,
    /// Combien de bits compte chacun de ses nombres.
    bits: u32,
}

const FILMS: [Film; 4] = [
    Film { name: "images-420.y4m", header: "It C420mpeg2", size: (188, 148), chroma: (2, 2), white: 0, bits: 8 },
    Film { name: "images-422.y4m", header: "C422", size: (160, 200), chroma: (2, 1), white: 64, bits: 8 },
    Film { name: "images-422p10.y4m", header: "C422p10", size: (160, 200), chroma: (2, 1), white: 64, bits: 10 },
    Film { name: "images-420p16.y4m", header: "C420p16", size: (188, 148), chroma: (2, 2), white: 0, bits: 16 },
];

impl Film {
    /// Dessine douze images, trame du haut d'abord, avec un peu de grain, et rend le chemin du film. La
    /// chroma suit la clarté, atténuée. Au-delà de 8 bits, le grain descend jusqu'au dernier.
    fn shoot(&self) -> PathBuf {
        let (width, height) = self.size;
        let mut bytes = format!("YUV4MPEG2 W{width} H{height} F25:1 {}\n", self.header).into_bytes();
        let (mut grain, fine) = (Lcg(1), 1u64 << (self.bits - 8));
        for frame in 0..12 {
            bytes.extend(b"FRAME\n");
            for ((sw, sh), strength) in [((1, 1), 12), (self.chroma, 4), (self.chroma, -3)] {
                for y in 0..height / sh {
                    for x in 0..width / sw {
                        let seen = scene(x * sw, y * sh, 2 * frame + y % 2);
                        let value = (128 + (seen - 128) * strength / 12 + grain.below(13) as i32 - 6) as u8;
                        let white = x * sw < self.white;
                        if self.bits == 8 {
                            bytes.push(if white { 255 } else { value });
                        } else {
                            let value = u64::from(value) * fine + grain.below(fine);
                            let value = if white { 256 * fine - 1 } else { value };
                            bytes.extend((value as u16).to_le_bytes());
                        }
                    }
                }
            }
        }
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(self.name);
        fs::write(&path, bytes).unwrap();
        path
    }
}

/// Ce que la caméra voit au pixel (x, y) à la trame `t` : un décor qui glisse, un trait d'une seule
/// ligne, qui clignoterait, et un objet rayé qui passe devant. Le plan change à la quinzième trame :
/// c'est maintenant la nuit, un carré blanc y file, et un éclair l'illumine.
fn scene(x: i32, y: i32, t: i32) -> i32 {
    let shot = 1 + t / 15;
    let (gx, gy) = (16 * x + 7 * shot * t, 16 * y - 3 * t);
    let (ox, oy) = (16 * (x - 40) - 58 * t, 16 * (y - 50) - 21 * t);
    let seen = if ox.abs() < 16 * 26 && oy.abs() < 16 * 20 {
        if (ox + oy / 2).rem_euclid(16 * 7) < 16 * 3 { 220 } else { 40 }
    } else if y == 100 && x > 60 {
        230
    } else {
        30 + (ground(gx, gy, 16 * 24, shot) + ground(gx, gy, 16 * 5, shot)) * 3 / 8
    };
    let square = (x - (20 * t - 290)).abs() < 16 && (y - 70).abs() < 16;
    match t {
        ..15 => seen,
        20 => 210 + seen / 8,
        _ if square => 245,
        _ => 10 + seen / 3,
    }
}

/// Un décor : des nombres tirés au sort aux nœuds d'un quadrillage de `cell` seizièmes de pixel, et
/// mélangés entre deux nœuds. Rien que des entiers : un sinus n'a pas partout les mêmes derniers
/// chiffres.
fn ground(x: i32, y: i32, cell: i32, shot: i32) -> i32 {
    let node = |i: i32, j: i32| {
        let mut print = Fnv::new();
        [i, j, cell, shot].iter().for_each(|n| print.add(&n.to_le_bytes()));
        (print.get() >> 40) as i32 & 255
    };
    let (i, j, u, v) = (x.div_euclid(cell), y.div_euclid(cell), x.rem_euclid(cell), y.rem_euclid(cell));
    let row = |j: i32| (node(i, j) * (cell - u) + node(i + 1, j) * u) / cell;
    (row(j) * (cell - v) + row(j + 1) * v) / cell
}

/// Les réglages d'une ligne. Un nom qui contient un espace est entre guillemets, comme au terminal.
fn words(settings: &str) -> Vec<String> {
    let mut quoted = false;
    let between = |c: char| {
        quoted ^= c == '"';
        c == ' ' && !quoted
    };
    settings.split(between).filter(|w| !w.is_empty()).map(|w| w.replace('"', "")).collect()
}

/// L'empreinte des images que le programme rend, l'en-tête du y4m mis à part. Huit chiffres suffisent.
fn fingerprint(film: &Path, settings: &[String]) -> String {
    let program = env::var_os("QTGMC").unwrap_or_else(|| OsString::from(env!("CARGO_BIN_EXE_qtgmc")));
    let run = Command::new(program)
        .args(["-", "-", "TFF=True"])
        .args(settings)
        .stdin(File::open(film).unwrap())
        .output()
        .unwrap();
    assert!(run.status.success(), "{settings:?}: {}", String::from_utf8_lossy(&run.stderr));
    let head = run.stdout.iter().position(|&b| b == b'\n').unwrap();
    let mut print = Fnv::new();
    print.add(&run.stdout[head + 1..]);
    format!("{:08x}", print.get() >> 32)
}

/// NNEDI3 et les débruiteurs demandent au processeur des inverses approchés, et chaque fabricant a sa façon
/// de les arrondir : sur un AMD, havsfunc ne rend pas non plus tout à fait les images qu'il rend sur un
/// Intel. ARM n'a pas ces instructions ; le programme y refait par le calcul la réponse d'un Intel.
fn rounds_like_intel() -> bool {
    #[cfg(target_feature = "sse2")]
    {
        #[cfg(target_arch = "x86")]
        use std::arch::x86::__cpuid;
        #[cfg(target_arch = "x86_64")]
        use std::arch::x86_64::__cpuid;
        let id = __cpuid(0);
        [id.ebx, id.edx, id.ecx].map(u32::to_le_bytes).concat() == b"GenuineIntel"
    }
    #[cfg(not(target_feature = "sse2"))]
    true
}

#[test]
fn images_are_those_of_havsfunc() {
    let films = FILMS.map(|film| film.shoot());
    let mut wrong = vec![];
    for line in CASES.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let (settings, expected) = line.split_once(" # ").expect(line);
        let got = films.each_ref().map(|film| fingerprint(film, &words(settings)));
        // Un tiret tient la place d'une sortie qui n'a pas de juge.
        let same = expected.split(' ').zip(&got).all(|(expected, got)| expected == "-" || expected == got);
        // Avec EdiMode=Bob, aucun inverse approché : les images sont les mêmes partout.
        if !same && (rounds_like_intel() || settings.contains("EdiMode=Bob")) {
            wrong.push(format!("{} # {}", settings.trim_end(), got.join(" ")));
        }
    }
    assert!(wrong.is_empty(), "{} of the cases of images.txt differ here:\n{}", wrong.len(), wrong.join("\n"));
}
