//! La recherche du mouvement sur la carte : rend-elle les vecteurs du processeur, et en combien de temps ?
//!
//! Le noyau est dans `recherche.cl`. Il mène un champ de vecteurs par groupe de fils : quatre par image rendue,
//! vers les deux images qui suivent et les deux qui précèdent.

use qtgmc::mvtools::{self, AnalyseParams, Blocks, Mv, PelPlane, SearchClip, SubPixel, Super, VectorField};
use qtgmc::opencl::{Arg, Device, Event};
use qtgmc::qtgmc::{Graph, Inject, Params, chain, resolve};
use rayon::prelude::*;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SOURCE: &str = include_str!("recherche.cl");
/// Les images que l'on garde sur la carte. Celles du bord n'ont pas toutes leurs voisines.
const IMAGES: usize = 36;
/// Les fils d'un groupe : huit vecteurs à la fois, huit fils pour chacun.
const GROUP: usize = 64;

/// Le clip où QTGMC cherche, préparé, et les réglages de sa recherche.
fn inputs(film: &Path) -> Result<(SearchClip, AnalyseParams), String> {
    let (header, clip) = qtgmc::y4m::open(film).map_err(|e| format!("{} : {e}", film.display()))?;
    let params = Params { tff: Some(header.interlace != 'b'), ..Params::default() };
    let mut graph = Graph::new(resolve(&params)?);
    chain(&clip, &Inject { faithful_stages: true, ..Inject::default() }, &mut graph)?;
    let (s, stretched) = (&graph.settings, graph.stages.get("dlr").ok_or("pas de clip de recherche")?);
    let (blk, overlap) = (s.block_size as usize, s.overlap as usize);
    let levels = mvtools::analyse_levels(stretched.fmt.w, stretched.fmt.h, blk, overlap);
    let sub = SubPixel::new(s.sub_pel as usize, s.sub_pel_interp as i32)?;
    let clip = mvtools::msuper_search(stretched, sub, levels, blk, s.chroma_motion);
    let prm = AnalyseParams {
        lambda: s.lambda as i32,
        lsad: s.lsad,
        pnew: s.pnew,
        pzero: s.pnew,
        plevel: s.plevel as i32,
        global: s.global_motion,
        ..AnalyseParams::qtgmc(blk, overlap, s.search_param as i32, s.pel_search as i32, s.chroma_motion)
    };
    Ok((clip, prm))
}

/// Une image préparée, d'un seul tenant, et ce que le noyau doit savoir de chaque niveau.
fn pack(image: &Super, prm: &AnalyseParams, lambdas: &mut Vec<u32>) -> (Vec<u8>, Vec<[i32; 17]>, usize) {
    let (mut bytes, mut levels, mut vectors) = (Vec::new(), Vec::new(), 0);
    let entire = &image.levels[0].luma;
    let blocks = Blocks::new(entire.w, entire.h, prm.blk, prm.overlap);
    let count = blocks.levels();
    for (i, level) in image.levels[..count].iter().enumerate() {
        let (here, luma, uv) = (blocks.at_level(i), &level.luma, level.uv.as_ref().expect("de la chroma"));
        let bits = luma.pel.trailing_zeros() as i32;
        let at = [add(&mut bytes, luma), add(&mut bytes, uv)];
        levels.push([
            here.nbx as i32, here.nby as i32, (luma.w - prm.blk) as i32, (luma.h - prm.blk) as i32,
            (luma.hpad >> i) as i32, (luma.vpad >> i) as i32, bits,
            at[0] as i32, (pitch(luma) * luma.rows) as i32, pitch(luma) as i32,
            at[1] as i32, (pitch(uv) * uv.rows) as i32, pitch(uv) as i32,
            vectors as i32, lambdas.len() as i32, i32::from(i == 0), i32::from(i == count - 1),
        ]);
        vectors += here.count();
        // L'amende d'après la moitié de la SAD attendue, calculée ici une fois pour toutes, comme MVTools.
        let lambda = f64::from((prm.lambda / (luma.pel * luma.pel) as i32) << (prm.plevel as usize * i));
        let lsad = prm.lsad * (prm.blk * prm.blk) as i64 / 64;
        lambdas.extend((0..=48960).map(|half: i64| {
            let trust = lsad as f64 / (lsad + half) as f64;
            (lambda * trust * trust) as i64 as u32
        }));
    }
    // Un vecteur se lit par mots de quatre octets, dont le dernier peut dépasser.
    bytes.resize(bytes.len().next_multiple_of(64) + 64, 0);
    (bytes, levels, vectors)
}

/// Les octets d'une ligne sur la carte : un multiple de 64, pour qu'un bloc source commence toujours sur un mot.
fn pitch<const C: usize>(plane: &PelPlane<C>) -> usize {
    plane.pitch.next_multiple_of(64)
}

/// Ajoute un plan et ses sous-plans, et rend la place de son coin.
fn add<const C: usize>(bytes: &mut Vec<u8>, plane: &PelPlane<C>) -> usize {
    let start = bytes.len();
    for sub in &plane.sub[..plane.pel * plane.pel] {
        for line in sub.chunks_exact(plane.pitch).take(plane.rows) {
            bytes.extend(line);
            bytes.resize(bytes.len() + pitch(plane) - plane.pitch, 0);
        }
    }
    start + plane.vpad * pitch(plane) + C * plane.hpad
}

fn finish(device: &Device, end: Event) -> Result<(), String> {
    device.flush()?;
    while !end.is_over()? {
        std::thread::sleep(Duration::from_micros(200));
    }
    Ok(())
}

/// Le temps du processeur, tous ses fils au travail, pour les mêmes champs, et les vecteurs qu'il trouve.
fn processor(clip: &SearchClip, prm: &AnalyseParams, pairs: &[[i32; 2]]) -> (f64, Vec<VectorField>) {
    let images: Vec<Arc<Super>> = (0..IMAGES).into_par_iter().map(|n| clip.node.get(n)).collect();
    let search = |_| -> Vec<VectorField> {
        pairs.par_iter().map(|p| mvtools::analyse(&images[p[0] as usize], &images[p[1] as usize], prm)).collect()
    };
    let mut times: Vec<f64> = Vec::new();
    let mut fields = Vec::new();
    for turn in 0..4 {
        let start = Instant::now();
        fields = search(turn);
        times.push(start.elapsed().as_secs_f64());
    }
    times.sort_by(f64::total_cmp);
    (times[1], fields)
}

/// `variant` : ce que l'on définit à la compilation, BY_ROWS, FOUR_BYTES ou rien ; `flights`, le nombre d'images
/// que l'on cherche à la fois ; `rounds`, combien de fois on recommence.
pub fn tell(film: &Path, card: Option<usize>, variant: &str, flights: &[usize], rounds: usize) {
    if let Err(e) = search(film, card, variant, flights, rounds) {
        eprintln!("    ERREUR : {e}");
    }
}

fn search(film: &Path, card: Option<usize>, variant: &str, flights: &[usize], rounds: usize) -> Result<(), String> {
    let (clip, prm) = inputs(film)?;
    let pairs: Vec<[i32; 2]> =
        (2..IMAGES - 2).flat_map(|n| [1, -1, 2, -2].map(|d| [n as i32, n as i32 + d])).collect();
    if card.is_none() {
        let (seconds, _) = processor(&clip, &prm, &pairs);
        eprintln!("processeur : {:.2} ms par image", seconds * 1000.0 / (pairs.len() / 4) as f64);
        return Ok(());
    }
    let fields: Vec<VectorField> = pairs
        .par_iter()
        .map(|p| mvtools::analyse(&clip.node.get(p[0] as usize), &clip.node.get(p[1] as usize), &prm))
        .collect();
    let mut lambdas = Vec::new();
    let (first, levels, field_size) = pack(&clip.node.get(0), &prm, &mut lambdas);
    let image_size = first.len();
    let mut images = first;
    for n in 1..IMAGES {
        images.extend(pack(&clip.node.get(n), &prm, &mut Vec::new()).0);
    }

    let device = Arc::new(Device::open(card)?);
    let span = 2 * (clip.w / 2 + clip.h / 2);
    let options = format!(
        "-DNBX={} -DSPAN={span} -DPNEW={} -DPZERO={} -DPGLOBAL={} -DBADSAD={} {}",
        levels[0][0], prm.pnew, prm.pzero, prm.pglobal, prm.badsad * 4,
        variant.split(',').filter(|v| !v.is_empty()).map(|v| format!("-D{v} ")).collect::<String>()
    );
    let bits = levels[0][6];
    let entire = device.build(SOURCE, &format!("{options} -DFINEST=1 -DBITS={bits}"))?;
    let reduced = device.build(SOURCE, &format!("{options} -DFINEST=0 -DBITS=0"))?;
    let mut searches = [entire.kernel(c"search")?, reduced.kernel(c"search")?];
    let mut predict = reduced.kernel(c"predict")?;
    let on_card = device.buffer(images.len())?;
    // SAFETY : `images` vit jusqu'à la fin de cette fonction, et l'on attend.
    finish(&device, unsafe { on_card.write(&images)? })?;
    let geometry: Vec<u32> = levels.iter().flatten().map(|&v| v as u32).collect();
    let (geometry, lambdas) = (device.constants(&geometry)?, device.constants(&lambdas)?);

    for &flight in flights {
        let some: Vec<[i32; 2]> = pairs.iter().copied().cycle().take(4 * flight).collect();
        let on = |size: usize| device.buffer(size);
        let (vectors, drifts, wide) = (on(8 * field_size * some.len())?, on(8 * some.len())?, on(4)?);
        let wanted: Vec<u32> = some.iter().flatten().map(|&v| v as u32).collect();
        let wanted = device.constants(&wanted)?;
        // SAFETY : on attend.
        finish(&device, unsafe { wide.write(&[0; 4])? })?;
        let mut run = |level: usize| -> Result<Event, String> {
            let int = |v: usize| Arg::Int(v as i32);
            let size = [some.len() * GROUP];
            if level + 1 < levels.len() {
                let args = [Arg::Buffer(&geometry), int(level), Arg::Buffer(&vectors), int(field_size), Arg::Buffer(&drifts)];
                predict.enqueue(&args, &[0], &size, &[GROUP])?;
            }
            let args = [
                Arg::Buffer(&on_card), int(image_size), Arg::Buffer(&wanted), Arg::Buffer(&geometry), int(level),
                Arg::Buffer(&lambdas), Arg::Buffer(&vectors), int(field_size), Arg::Buffer(&drifts), Arg::Buffer(&wide),
            ];
            searches[usize::from(level > 0)].enqueue(&args, &[0], &size, &[GROUP])
        };
        // Un tour pour rien : la carte s'éveille. Windows arrête une carte qui ne répond plus pendant deux
        // secondes : on va donc de la plus petite image à l'entière, et l'on s'arrête si la suivante, d'après
        // le nombre de ses blocs, risque d'être trop longue.
        let blocks = |level: usize| f64::from(levels[level][0] * levels[level][1]);
        let (mut longest, mut each) = (0.0f64, 0.0f64);
        for level in (0..levels.len()).rev() {
            let expected = each * blocks(level) * 1.5;
            if expected > 0.8 {
                eprintln!("    {flight:3} images à la fois : trop long, je m'arrête ({expected:.2} s prévues)");
                return Ok(());
            }
            let start = Instant::now();
            finish(&device, run(level)?)?;
            let seconds = start.elapsed().as_secs_f64();
            // Les toutes petites images ne disent rien : l'envoi y dure plus que le calcul.
            each = if blocks(level) > 100.0 { seconds / blocks(level) } else { 0.0 };
            longest = longest.max(seconds);
        }
        let mut times: Vec<f64> = Vec::new();
        if longest < 0.7 {
            for _ in 0..rounds {
                let start = Instant::now();
                let mut end = None;
                for level in (0..levels.len()).rev() {
                    end = Some(run(level)?);
                }
                finish(&device, end.expect("au moins un niveau"))?;
                times.push(start.elapsed().as_secs_f64());
            }
        }
        let mut found = vec![0u8; 8 * field_size * some.len()];
        let mut missed = [0u8; 4];
        // SAFETY : on attend.
        unsafe {
            finish(&device, vectors.read(&mut found)?)?;
            finish(&device, wide.read(&mut missed)?)?;
        }
        let differ: usize = (0..some.len()).map(|i| {
            let one = &found[8 * field_size * i..][..8 * field_size];
            different(one, &fields[i % fields.len()], &levels)
        }).sum();
        times.sort_by(f64::total_cmp);
        let middle = times.get(times.len() / 2).map_or(f64::NAN, |t| t * 1000.0 / flight as f64);
        eprintln!(
            "    {flight:3} images à la fois : {middle:6.2} ms par image ; vecteurs différents : {differ} sur {} ; \
             à chercher plus loin : {} ; ordre le plus long : {:.0} ms",
            field_size * some.len(), i32::from_le_bytes(missed), longest * 1000.0
        );
    }
    Ok(())
}

/// Combien de vecteurs d'un champ, à tous les niveaux, ne sont pas ceux du processeur.
fn different(found: &[u8], field: &VectorField, levels: &[[i32; 17]]) -> usize {
    let all = std::iter::once(&field.mv).chain(&field.coarser);
    levels.iter().zip(all).map(|(level, wanted): (_, &Vec<Mv>)| {
        let here = &found[8 * level[13] as usize..];
        wanted.iter().zip(here.chunks_exact(8)).filter(|(v, b)| {
            let word = |i: usize| i32::from_le_bytes(b[i..i + 4].try_into().unwrap());
            let (xy, sad) = (word(0), word(4));
            (v.x, v.y, v.sad) != (xy << 16 >> 16, xy >> 16, i64::from(sad))
        }).count()
    }).sum()
}
