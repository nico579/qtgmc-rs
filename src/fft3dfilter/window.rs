//! La fenêtre d'un bloc, et le cosinus dont elle est faite.
//!
//! La fenêtre monte de zéro à un sur les dix premiers pixels d'un bloc, reste à un, et redescend sur
//! les dix derniers. Ses bords sont des quarts d'onde. Là où deux blocs se recouvrent, l'un descend
//! pendant que l'autre monte, et les carrés de leurs deux poids font un.
//!
//! La formule tient en une ligne : cos(π · (i + 0,5) / 20) pour la descente. Mais Visual Studio, qui a
//! compilé la DLL de la référence, avait la permission d'aller au plus court (`/fp:fast`). Il a remplacé
//! la division par un inverse approché, et le cosinus par le sien, qui en calcule quatre d'un coup. Dix
//! n'est pas un multiple de quatre : les deux derniers passent par le cosinus ordinaire. On refait tout
//! cela à l'identique, sans quoi le dernier chiffre changerait.

use super::blocks::OVERLAP;
use crate::simd::rcp_newton;
use std::f32::consts::{FRAC_1_PI, FRAC_PI_2, PI};

/// Les deux bords de la fenêtre ; entre eux, elle vaut un.
#[derive(Clone)]
pub(super) struct Window {
    pub(super) rise: [f32; OVERLAP],
    pub(super) fall: [f32; OVERLAP],
}

impl Window {
    pub(super) fn new() -> Window {
        let width = (2 * OVERLAP) as f32;
        let (quick, exact) = (rcp_newton(width), 1.0 / width);
        let by_fours = OVERLAP / 4 * 4;
        let edge = |first: i32| {
            std::array::from_fn(|i| {
                let angle = (first + i as i32) as f32 * PI + FRAC_PI_2;
                if i < by_fours { cos_by_fours(angle * quick) } else { libm::cos(f64::from(angle * exact)) as f32 }
            })
        };
        Window { rise: edge(-(OVERLAP as i32)), fall: edge(0) }
    }
}

/// Le cosinus que Visual Studio a mis dans la DLL, opération par opération, pour un angle de moins de
/// 10 000 radians.
///
/// Le cosinus de x est le sinus de x + π/2. On retire à cet angle les n demi-tours qu'il contient ; le
/// sinus du petit angle qui reste est un polynôme, dont chaque demi-tour change le signe.
fn cos_by_fours(angle: f32) -> f32 {
    /// Ajouté puis retranché, ce nombre arrondit à l'entier : à cette grandeur, un f32 n'a plus de
    /// place pour une fraction.
    const ROUNDER: f32 = 12_582_912.0;
    /// π en quatre morceaux. Les premiers sont assez courts pour que leur produit par n tombe juste.
    const PI_PARTS: [f32; 4] = [3.140625, 9.675_026e-4, 1.509_906_7e-7, 5.126_688e-12];

    let x = angle.abs();
    let shifted = x + FRAC_PI_2;
    if shifted == FRAC_PI_2 {
        return 1.0;
    }
    let turns = FRAC_1_PI * shifted + ROUNDER;
    // Un demi de moins : on part de x, et non de x + π/2.
    let n = (turns - ROUNDER) - 0.5;
    let rest = PI_PARTS.iter().fold(x, |rest, part| rest - part * n);
    // Le nombre de demi-tours est impair si le dernier bit de `turns` vaut un.
    let signed = if turns.to_bits() & 1 == 1 { -rest } else { rest };

    let square = rest * rest;
    let p = 2.605_780_5e-6 * square - 1.980_960_2e-4;
    let p = p * square + 8.333_063e-3;
    let p = p * square - 0.166_666_6;
    signed + p * (square * signed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ce cosinus reste à deux unités du dernier chiffre du vrai, et vaut un en zéro.
    #[test]
    fn cos_by_fours_is_a_cosine() {
        assert_eq!(cos_by_fours(0.0), 1.0);
        for i in -200..=200 {
            let x = i as f32 * 0.0078;
            let (v, want) = (cos_by_fours(x), f64::from(x).cos() as f32);
            assert!((v.to_bits() as i64 - want.to_bits() as i64).abs() <= 2, "x = {x} : {v} contre {want}");
        }
    }

    #[test]
    fn overlapping_windows_complete_each_other() {
        let Window { rise, fall } = Window::new();
        for (i, (rise, fall)) in rise.iter().zip(fall).enumerate() {
            let sum = rise * rise + fall * fall;
            assert!((sum - 1.0).abs() < 1e-5, "i = {i} : {sum}");
        }
    }
}
