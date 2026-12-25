//! La commande de tous les jours, `qtgmc video.mpg video-50p.mp4`, avec un vrai ffmpeg.
//!
//! On dessine de petits films, on les confie au programme, et l'on regarde ce qu'il en a fait. Il y faut
//! ffmpeg, que tout le monde n'a pas : cet essai ne part donc que si on le demande.
//!
//!     cargo test --release --test ffmpeg -- --ignored

use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const FOLDER: &str = env!("CARGO_TARGET_TMPDIR");

/// Lance un programme dans le dossier des essais. Les mots de la commande sont séparés par des espaces.
fn run(program: &str, words: &str) -> Output {
    let mut command = Command::new(program);
    let run = command.current_dir(FOLDER).args(words.split(' ')).stdin(Stdio::null()).output();
    run.unwrap_or_else(|e| panic!("{program}: {e}"))
}

/// Lance ffmpeg, et rend ce qu'il écrit sur sa sortie.
fn ffmpeg(words: &str) -> Vec<u8> {
    let run = run("ffmpeg", &format!("-v error -y {words}"));
    assert!(run.status.success(), "ffmpeg {words}\n{}", String::from_utf8_lossy(&run.stderr));
    run.stdout
}

fn qtgmc(words: &str) {
    let run = run(env!("CARGO_BIN_EXE_qtgmc"), words);
    assert!(run.status.success(), "qtgmc {words}\n{}", String::from_utf8_lossy(&run.stderr));
}

/// Huit secondes d'une mire animée, entrelacée, trame du haut d'abord, et d'un sifflement qui monte, pour
/// qu'aucun instant ne ressemble à un autre. Chaque essai a son film, car ils tournent ensemble.
fn film(name: &str) {
    ffmpeg(&format!(
        "-f lavfi -i testsrc2=s=192x160:r=50:d=8 -f lavfi -i aevalsrc=sin(300*t*t)/4:s=48000:d=8 \
         -vf interlace=scan=tff:lowpass=off,format=yuv422p -c:v ffv1 -c:a pcm_s16le {name}"
    ));
}

/// Les images d'une vidéo, sans l'en-tête, où ffmpeg et nous n'écrivons pas les mêmes remarques.
fn pictures(video: &str) -> Vec<u8> {
    let mut y4m = ffmpeg(&format!("-i {video} -f yuv4mpegpipe -"));
    let head = y4m.iter().position(|&b| b == b'\n').unwrap();
    y4m.split_off(head + 1)
}

fn sound(video: &str) -> Vec<u8> {
    ffmpeg(&format!("-i {video} -map 0:a -f s16le -"))
}

#[test]
#[ignore = "needs ffmpeg"]
fn the_simple_command_writes_the_same_pictures_and_the_sound() {
    film("whole.mkv");
    ffmpeg("-i whole.mkv -f yuv4mpegpipe whole.y4m");
    qtgmc("whole.y4m whole-50p.y4m -y Preset=Draft");
    qtgmc("whole.mkv whole-50p.mkv -y Preset=Draft -- -c:v ffv1 -c:a copy");
    assert!(pictures("whole-50p.mkv") == pictures("whole-50p.y4m"), "les images diffèrent");
    assert!(sound("whole-50p.mkv") == sound("whole.mkv"), "le son diffère");
    // Et tel qu'on l'écrit d'abord, sans rien préciser.
    qtgmc("whole.mkv whole-50p.mp4 -y Preset=Draft");
    let frames = ffmpeg("-i whole-50p.mp4 -map 0:v -f framecrc -");
    assert_eq!(frames.split(|&b| b == b'\n').filter(|line| line.starts_with(b"0,")).count(), 400);
}

/// L'extrait part de l'image demandée, même s'il a fallu commencer à lire plus tôt.
#[test]
#[ignore = "needs ffmpeg"]
fn an_excerpt_is_cut_where_asked() {
    film("cut.mkv");
    ffmpeg("-i cut.mkv -vf trim=start_frame=150:end_frame=175,setpts=PTS-STARTPTS -f yuv4mpegpipe cut.y4m");
    qtgmc("cut.y4m cut-50p.y4m -y Preset=Draft");
    qtgmc("cut.mkv cut-50p.mkv -y Preset=Draft --ss 6 --t 1 -- -c:v ffv1 -c:a pcm_s16le");
    assert!(pictures("cut-50p.mkv") == pictures("cut-50p.y4m"), "les images diffèrent");
    // Le son est celui que ffmpeg donne à qui le lui demande sans nous. Certaines versions le font partir un
    // tiers de milliseconde trop tôt.
    let excerpt = ffmpeg("-ss 6 -t 1 -i cut.mkv -map 0:a -f s16le -");
    assert!(sound("cut-50p.mkv") == excerpt, "le son diffère");
}

/// Dans un flux MPEG, l'image et le son ne commencent pas au même instant : ils doivent garder leur distance.
#[test]
#[ignore = "needs ffmpeg"]
fn sound_and_picture_keep_their_distance() {
    film("both.mkv");
    ffmpeg("-i both.mkv -c:v mpeg2video -flags +ildct+ilme -b:v 4M -c:a mp2 both.ts");
    ffmpeg("-i both.ts -itsoffset 0.6 -i both.ts -map 0:v -map 1:a -c copy late-sound.ts");
    ffmpeg("-itsoffset 0.6 -i both.ts -i both.ts -map 0:v -map 1:a -c copy late-picture.ts");
    // Quand commence le son, en millisecondes, et combien il y a d'images. Une ligne de framecrc dit le flux,
    // puis deux fois l'heure (celle de décoder, celle de montrer), la durée, la taille et la somme.
    let measure = |name: &str| {
        qtgmc(&format!("{name}.ts {name}.mkv -y TFF=True Preset=Draft -- -c:v ffv1 -c:a pcm_s16le"));
        let list = ffmpeg(&format!("-i {name}.mkv -map 0:a -map 0:v -c copy -f framecrc -"));
        let list = String::from_utf8(list).unwrap();
        let mut sound = list.lines().filter_map(|line| line.strip_prefix("0,")?.split(',').nth(1));
        let start: i64 = sound.next().unwrap().trim().parse().unwrap();
        (start, list.lines().filter(|line| line.starts_with("1,")).count())
    };
    let (sound, frames) = measure("late-sound");
    assert!((560..=640).contains(&sound) && (398..=402).contains(&frames), "{sound} ms, {frames} images");
    // L'image attend son tour : la première est répétée pendant ce temps, à cinquante par seconde.
    let (sound, frames) = measure("late-picture");
    assert!((0..=40).contains(&sound) && (428..=432).contains(&frames), "{sound} ms, {frames} images");
}

/// Dans beaucoup de captures, la clarté va de 0 à 255. Une archive la garde ainsi ; une vidéo à regarder est
/// ramenée à l'échelle des téléviseurs, de 16 à 235.
#[test]
#[ignore = "needs ffmpeg"]
fn brightness_suits_the_use() {
    ffmpeg(
        "-f lavfi -i color=gray:s=256x160:r=25:d=1 -vf format=yuvj422p,geq=lum=X:cb=128:cr=128 \
         -c:v mjpeg -q:v 2 full.avi",
    );
    let brightness = |video: &str| {
        let luma = ffmpeg(&format!("-i {video} -vf extractplanes=y -f rawvideo -"));
        (*luma.iter().min().unwrap(), *luma.iter().max().unwrap())
    };
    qtgmc("full.avi full-50p.mkv -y TFF=True Preset=Draft -- -c:v ffv1");
    let (darkest, brightest) = brightness("full-50p.mkv");
    assert!(darkest < 4 && brightest > 251, "de {darkest} à {brightest}");
    qtgmc("full.avi full-50p.mp4 -y TFF=True Preset=Draft");
    let (darkest, brightest) = brightness("full-50p.mp4");
    assert!((13..20).contains(&darkest) && (231..239).contains(&brightest), "de {darkest} à {brightest}");
}

/// Quand quelque chose ne va pas, le programme le dit, et ne laisse ni n'abîme de fichier.
#[test]
#[ignore = "needs ffmpeg"]
fn failures_are_told_and_leave_nothing() {
    film("broken.mkv");
    ffmpeg("-i broken.mkv -c:v huffyuv -c:a copy broken.avi");
    let refused = |words: &str, why: &str| {
        let run = run(env!("CARGO_BIN_EXE_qtgmc"), words);
        let message = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && message.contains(why), "qtgmc {words}\n{message}");
    };
    let output = Path::new(FOLDER).join("broken.mp4");
    let _ = fs::remove_file(&output);
    refused("missing.mpg broken.mp4", "ffmpeg could not read missing.mpg");
    refused("broken.avi broken.mp4", "'TFF' must be set");
    refused("broken.mkv broken.mp4 Preset=Draft -- -c:v none-such", "ffmpeg could not write broken.mp4");
    assert!(!output.exists());
    fs::write(&output, "précieux").unwrap();
    refused("broken.mkv broken.mp4 Preset=Draft", "already exists");
    assert_eq!(fs::read_to_string(&output).unwrap(), "précieux");
}
