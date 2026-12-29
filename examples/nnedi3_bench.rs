//! Mesure NNEDI3 sur une image de synthèse, avec les réglages de Slower. Il ne demande aucune vidéo :
//!
//!     cargo run --release --example nnedi3_bench

use qtgmc::nnedi3::{Nnedi3, Params};
use qtgmc::pixel::Depth;
use qtgmc::plane::Plane;
use std::hint::black_box;
use std::time::Instant;

fn main() {
    // Des bandes obliques et bruitées, où le tri de NNEDI3 envoie beaucoup de pixels au réseau.
    let mut seed = 12345u32;
    let image = Plane::from_rows(720, 576, |y, row| {
        for (x, pixel) in row.iter_mut().enumerate() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let stripe = if (x + 2 * y) % 23 < 11 { 180 } else { 40 };
            *pixel = stripe + (seed >> 27) as u8;
        }
    });
    let nnedi3 = Nnedi3::new(&Params { nsize: 1, nns: 1, ..Params::default() }, Depth::EIGHT).unwrap();
    let times = 10;
    let started = Instant::now();
    for parity in (0..2).cycle().take(times) {
        black_box(nnedi3.bob_plane(&image, parity));
    }
    println!("{:.1} ms par plan de 720 x 576", started.elapsed().as_secs_f64() * 1000.0 / times as f64);
}
