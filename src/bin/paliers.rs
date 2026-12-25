//! Essai : comment ce processeur x86 estime l'inverse (`rcpps`) et l'inverse de la racine (`rsqrtps`).
//! De combien de bits de l'entrée dépend la réponse, combien de bits elle a, et si elle suit l'exposant.

#[cfg(target_arch = "x86_64")]
fn main() {
    use std::arch::x86_64::*;
    use std::collections::HashSet;
    // SAFETY : tout processeur x86-64 a SSE.
    let rcp = |x: f32| unsafe { _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(x))) };
    // SAFETY : de même.
    let rsqrt = |x: f32| unsafe { _mm_cvtss_f32(_mm_rsqrt_ss(_mm_set_ss(x))) };
    let functions: [(&str, &dyn Fn(f32) -> f32, u32); 2] = [("rcpps", &rcp, 23), ("rsqrtps", &rsqrt, 24)];
    for (name, f, bits) in functions {
        // Toutes les entrées de [1, 2[, ou de [1, 4[ pour la racine.
        let one = 1f32.to_bits();
        let all: Vec<u32> = (0..1u32 << bits).map(|i| f(f32::from_bits(one + i)).to_bits()).collect();
        let steps = 1 + all.windows(2).filter(|w| w[0] != w[1]).count();
        let falling = all.windows(2).all(|w| w[0] >= w[1]);
        let distinct = all.iter().collect::<HashSet<_>>().len();
        let zeros = all.iter().fold(0, |z, v| z | v).trailing_zeros();
        // Le plus grand palier aligné sur lequel la réponse ne change jamais.
        let aligned = (0..=bits).rev().find(|&k| all.chunks(1 << k).all(|c| c.iter().all(|v| v == &c[0]))).unwrap();
        println!("{name} : {steps} paliers, {distinct} valeurs, {}décroissante, {} bits de mantisse au plus", if falling { "" } else { "PAS " }, 23 - zeros);
        println!("    constante par tranches de 2^{aligned} entrées, soit {} tranches par octave", (1u32 << bits >> aligned) / (bits - 22));
        // La réponse suit-elle l'exposant ?
        let step = if bits == 23 { 1 } else { 2 };
        let mut same = true;
        for e in (-100i32..=100).step_by(step) {
            let scale = f32::from_bits(((127 + e) as u32) << 23);
            let back = f32::from_bits(((127 + if bits == 23 { e } else { e / 2 }) as u32) << 23);
            same &= (0..all.len()).step_by(977).all(|i| f(f32::from_bits(one + i as u32) * scale) * back == f32::from_bits(all[i]));
        }
        println!("    suit l'exposant : {same} ; en 1 : {:08x}", all[0]);
        // L'erreur la plus grande, et l'écart à la règle d'Intel.
        let exact = |i: usize| { let x = f32::from_bits(one + i as u32) as f64; if bits == 23 { 1.0 / x } else { 1.0 / x.sqrt() } };
        let worst = (0..all.len()).map(|i| (f32::from_bits(all[i]) as f64 / exact(i) - 1.0).abs()).fold(0.0, f64::max);
        println!("    erreur au plus 2^{:.2}", worst.log2());
        // La réponse est-elle l'inverse du milieu de la tranche, arrondi à n bits ?
        for keep in 9..=15u32 {
            let bad = (0..all.len()).step_by(1 << aligned).filter(|&i| {
                let middle = f32::from_bits(one + i as u32 + (1 << aligned >> 1)) as f64;
                let y = if bits == 23 { 1.0 / middle } else { 1.0 / middle.sqrt() };
                let unit = 2f64.powi(y.log2().floor() as i32 - keep as i32);
                ((y / unit).round() * unit) as f32 != f32::from_bits(all[i])
            }).count();
            println!("    milieu arrondi à {keep} bits : {bad} tranches fausses sur {}", all.len() >> aligned);
        }
    }
}

#[cfg(not(target_arch = "x86_64"))]
fn main() {
    println!("pas un processeur x86");
}
