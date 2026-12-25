//! Essai : quelles écritures des noyaux un pilote OpenCL accepte-t-il, et en combien de temps ? Chacune
//! s'essaie dans un processus à part, qu'on arrête s'il ne répond plus.

use qtgmc::opencl::{Arg, Device};
use std::sync::Arc;
use std::time::{Duration, Instant};

const KERNELS: &str = include_str!("../../nnedi3/kernels.cl");
const LOOP: &str = "            for (int i = 0; i < COLUMNS * ROWS; i++) {\n                float16 v";

/// Le source d'une variante, ses options, et la taille de ses groupes.
fn variant(name: &str) -> (String, String, usize) {
    let source = KERNELS.replace("\r\n", "\n");
    let swap = |a: &str, b: &str| {
        assert!(source.matches(a).count() == 1, "{name} : {a}");
        source.replace(a, b)
    };
    let (source, more, group) = match name {
        "tel quel" => (source, "", 64),
        "groupes de 1" => (source, "", 1),
        "sans optimisation" => (source, "-cl-opt-disable", 64),
        "sans deroulage" => (swap(LOOP, &format!("            __attribute__((opencl_unroll_hint(1)))\n{LOOP}")), "", 64),
        "fma remplace" => (source.replace("fma(", "mad("), "", 64),
        "huit par huit" => {
            let i = source.find("            float16 credits = 0.0f, proposals = 0.0f;\n").unwrap();
            let j = source.find("            credits = fma((float16)inverse").unwrap();
            let body = "            float8 c0 = 0.0f, c1 = 0.0f, p0 = 0.0f, p1 = 0.0f;
            for (int i = 0; i < COLUMNS * ROWS; i++) {
                float8 v = convert_float(window[i / COLUMNS * pitch + i % COLUMNS]);
                global const float *from = weights + (block * COLUMNS * ROWS + i) * 32;
                c0 = fma(vload8(0, from), v, c0);
                c1 = fma(vload8(1, from), v, c1);
                p0 = fma(vload8(2, from), v, p0);
                p1 = fma(vload8(3, from), v, p1);
            }
            float16 credits = (float16)(c0, c1), proposals = (float16)(p0, p1);
";
            (format!("{}{body}{}", &source[..i], &source[j..]), "", 64)
        }
        _ => panic!("{name} ?"),
    };
    (source, format!("-cl-fp32-correctly-rounded-divide-sqrt -DCOLUMNS=16 -DROWS=6 -DNETWORKS=1 -DBLOCKS=2 -DMARGIN=32 {more}"), group)
}

pub const ALL: [&str; 6] = ["tel quel", "groupes de 1", "sans optimisation", "sans deroulage", "fma remplace", "huit par huit"];

fn one(name: &str, card: Option<usize>) -> Result<(), String> {
    let (source, options, group) = variant(name);
    let clock = Instant::now();
    let say = |what: &str| eprintln!("    {:7.2} s {what}", clock.elapsed().as_secs_f64());
    let device = Arc::new(Device::open(card)?);
    say(&device.name());
    let program = device.build(&source, &options)?;
    say("programme compile");
    let (mut screen, mut predict) = (program.kernel(c"screen")?, program.kernel(c"predict")?);
    say("noyaux crees");
    // Une image de 256 sur 32 lignes absentes, et des poids quelconques.
    let (w, missing, pitch) = (256usize, 32usize, 320usize);
    let size = pitch * (missing + 5);
    let given: Vec<u8> = (0..size).map(|i| (i * i / 7 + i) as u8).collect();
    let weights: Vec<f32> = (0..2 * 96 * 32).map(|i| (i % 17) as f32 * 0.001 - 0.008).collect();
    let (weights, biases) = (device.constants(&weights)?, device.constants(&[0.1f32; 64])?);
    let first: Vec<f32> = (0..256).map(|i| (i % 13) as f32 * 0.01 - 0.06).collect();
    let (first, last) = (device.constants(&first)?, device.constants(&[-0.5f32; 24])?);
    let estimates = device.constants(&[0x3f7f_f000u32; 12288])?;
    let (input, output, hard, counts) = (device.buffer(size)?, device.buffer(size)?, device.buffer(4 * w * missing)?, device.buffer(8)?);
    let zeros = [0u8; 8];
    let mut guessed = vec![0u8; size];
    // SAFETY : les tampons vivent jusqu'à la fin de cette fonction, qui attend tout.
    unsafe {
        input.write(&given)?;
        counts.write(&zeros)?;
    }
    say("tampons remplis");
    let args = [
        Arg::Buffer(&input), Arg::Int(w as i32), Arg::Buffer(&first), Arg::Buffer(&last), Arg::Buffer(&estimates),
        Arg::Buffer(&output), Arg::Int(pitch as i32), Arg::Buffer(&hard), Arg::Buffer(&counts),
    ];
    let end = screen.enqueue(&args, &[0, 0], &[64, missing], &[group, 1])?;
    say("trieur lance");
    device.flush()?;
    say("trieur envoye");
    while !end.is_over()? {
        std::thread::sleep(Duration::from_millis(1));
    }
    say("trieur fini");
    let args = [
        Arg::Buffer(&input), Arg::Buffer(&hard), Arg::Buffer(&counts), Arg::Buffer(&weights), Arg::Buffer(&biases),
        Arg::Buffer(&estimates), Arg::Buffer(&output), Arg::Int(pitch as i32),
    ];
    let end = predict.enqueue(&args, &[0], &[w * missing], &[group])?;
    say("predicteur lance");
    device.flush()?;
    say("predicteur envoye");
    while !end.is_over()? {
        std::thread::sleep(Duration::from_millis(1));
    }
    say("predicteur fini");
    // SAFETY : de même.
    let end = unsafe { output.read(&mut guessed)? };
    device.flush()?;
    while !end.is_over()? {
        std::thread::sleep(Duration::from_millis(1));
    }
    // Les marges ne sont jamais écrites : on ne compte que l'image.
    let sum: u64 = (0..missing).flat_map(|y| &guessed[y * pitch..][..w]).map(|&v| u64::from(v)).sum();
    say(&format!("relu, somme {sum}"));
    Ok(())
}

/// Essaie une variante sur la carte de rang `card`, et dit où elle en est.
pub fn tell(name: &str, card: Option<usize>) {
    if let Err(e) = one(name, card) {
        eprintln!("    ERREUR : {e}");
    }
}
