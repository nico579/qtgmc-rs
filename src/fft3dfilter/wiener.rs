//! Retirer à chaque onde ce que le bruit a dû lui donner.
//!
//! On ne sait pas quel bruit une onde a reçu, mais on sait combien il pèse en moyenne : c'est sa
//! puissance, `noise`. Une onde de puissance P garde donc la part (P - noise) / P de sa hauteur, et rien
//! si elle ne dépasse pas le bruit. La forte passe presque intacte, la faible s'éteint. C'est le filtre
//! de Norbert Wiener.
//!
//! L'aplat est à part. La fenêtre a creusé les bords du bloc, même d'une seule teinte, et il faut à ce
//! creux plusieurs ondes, dont de faibles. Les éteindre ferait paraître la grille des blocs dans les
//! ciels et sur les murs. On met donc de côté, avant de filtrer, l'aplat qui a la lumière du bloc, et on
//! le rend ensuite (`degrid`).
//!
//! Avec les images voisines, on juge mieux encore. Une onde, prise au même endroit dans trois images, est
//! une suite de trois nombres, qu'on décompose à son tour : une ne varie pas dans le temps, les autres y
//! tournent, dans un sens ou dans l'autre. Ce qui ne bouge pas se réunit dans la première, et devient
//! d'autant plus fort ; le bruit, qui change à chaque image, se partage entre toutes. Pour revenir à
//! l'image du milieu, il suffit de les additionner.

use super::blocks::{PIXELS, WAVES};
use crate::fftw::Complex;
use crate::pool::filled;
use std::sync::Arc;

/// Les ondes de l'image du milieu, sans leur bruit. `spectra` en donne une, trois ou cinq qui se
/// suivent, et `flat` est un bloc tout blanc.
pub(super) fn clean(spectra: &[Arc<Vec<Complex>>], flat: &[Complex], sigma: f32) -> Vec<Complex> {
    // La transformée additionne tous les pixels, et le bruit de chacun avec eux.
    let noise = spectra.len() as f32 * sigma * sigma * PIXELS as f32;
    match spectra {
        [now] => each_wave([now], flat, |[now], flat| denoise(now - flat, noise) + flat),
        [before, now, after] => {
            each_wave([before, now, after], flat, |waves, flat| over_three(waves, flat, noise))
        }
        [before2, before, now, after, after2] => {
            each_wave([before2, before, now, after, after2], flat, |waves, flat| over_five(waves, flat, noise))
        }
        _ => unreachable!("une, trois ou cinq images"),
    }
}

/// Applique `f` à chaque onde. Elle en reçoit la valeur dans chacune des N images, et celle qu'elle a
/// dans l'aplat qui a la lumière du bloc.
fn each_wave<const N: usize>(
    spectra: [&Arc<Vec<Complex>>; N],
    flat: &[Complex],
    f: impl Fn([Complex; N], Complex) -> Complex,
) -> Vec<Complex> {
    let mut out = filled(spectra[0].len(), Complex::default());
    for (b, out) in out.chunks_exact_mut(WAVES).enumerate() {
        let blocks = spectra.map(|waves| &waves[b * WAVES..][..WAVES]);
        // La première onde d'un bloc est la somme de ses pixels : elle dit sa lumière.
        let level = blocks[N / 2][0].re / flat[0].re;
        for (i, (out, &flat)) in out.iter_mut().zip(&flat[..WAVES]).enumerate() {
            *out = f(blocks.map(|waves| waves[i]), flat * level);
        }
    }
    out
}

/// Une onde, sans son bruit. Le petit nombre évite de diviser par zéro.
#[inline(always)]
fn denoise(wave: Complex, noise: f32) -> Complex {
    let power = wave.re * wave.re + wave.im * wave.im + 1e-15;
    let kept = (power - noise) / power;
    wave * if kept < 0.0 { 0.0 } else { kept }
}

/// Une onde de l'image du milieu, jugée sur trois images.
#[inline(always)]
fn over_three([before, now, after]: [Complex; 3], flat: Complex, noise: f32) -> Complex {
    const SIN120: f32 = 0.866_025_4;
    let sides = before + after;
    let still = now + sides - flat * 3.0;
    let half = now - sides * 0.5;
    let turn = Complex { re: SIN120 * (before.im - after.im), im: SIN120 * (after.re - before.re) };
    let sum = denoise(still, noise) + denoise(half + turn, noise) + denoise(half - turn, noise);
    // Dans la source, le tiers porte aussi sur l'aplat, compté trois fois. Le compilateur a simplifié.
    sum * (1.0 / 3.0) + flat
}

/// La même, jugée sur cinq. Les additions se suivent dans l'ordre où le compilateur de la référence les a
/// mises, et non dans celui de la source.
#[inline(always)]
fn over_five([before2, before, now, after, after2]: [Complex; 5], flat: Complex, noise: f32) -> Complex {
    const COS72: f32 = 0.309_017;
    const SIN72: f32 = 0.951_056_54;
    const COS144: f32 = -0.809_017;
    const SIN144: f32 = 0.587_785_25;
    // Ce qu'il a fait de (b - a) · k partout où la source l'écrit (-a + b) · k.
    let apart = |a: f32, b: f32, k: f32| b * k - a * k;

    let still = ((after + after2) + now) + (before + before2) - flat * 5.0;
    let slow = (before + after) * COS72 + (before2 + after2) * COS144 + now;
    let slow_turn = Complex {
        re: (before2.im - after2.im) * SIN144 + (before.im - after.im) * SIN72,
        im: apart(before2.re, after2.re, SIN144) + apart(before.re, after.re, SIN72),
    };
    let fast = (before2 + after2) * COS72 + (before + after) * COS144 + now;
    let fast_turn = Complex {
        re: apart(before2.im, after2.im, SIN72) + (before.im - after.im) * SIN144,
        im: apart(before.re, after.re, SIN144) + (before2.re - after2.re) * SIN72,
    };

    let still = denoise(still, noise);
    let slow = [denoise(slow + slow_turn, noise), denoise(slow - slow_turn, noise)];
    let fast = [denoise(fast + fast_turn, noise), denoise(fast - fast_turn, noise)];
    let sum = ((fast[1] + slow[1]) + still) + (fast[0] + slow[0]);
    sum * 0.2 + flat
}
