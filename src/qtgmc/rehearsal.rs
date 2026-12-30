//! La répétition : QTGMC, monté sur un film gris et minuscule.
//!
//! On y apprend ce que les réglages ne disent pas : jusqu'où la chaîne regarde dans le temps
//! ([`reads`]), et combien de fois elle demandera à chaque étape chacun de ses résultats ([`uses`]). On
//! ne le déduit pas, on regarde faire.
//!
//! Gris, donc partout pareil : aucune image n'y passe pour un changement de plan, où la chaîne
//! regarderait moins loin.

use super::settings::Settings;
use super::{Graph, Inject, assemble};
use crate::clip::{Clip, Format, Source, Uses};
use crate::nnedi3::Graphics;
use crate::pixel::Pixel;
use crate::plane::Frame;
use crate::stream;
use std::sync::{Arc, Mutex};

/// Combien d'images compte le film. Celles du milieu sont loin des deux bouts.
pub const LEN: usize = 128;

/// Sa taille : la plus petite où la chaîne se monte, et la suivante pour les blocs qui n'y tiennent pas.
const SIZES: [(usize, usize); 2] = [(96, 64), (384, 256)];

struct Grey<P> {
    len: usize,
    frame: Arc<Frame<P>>,
    /// La première et la dernière image qu'on lui a demandées.
    asked: Mutex<Option<(usize, usize)>>,
}

impl<P: Pixel> Source<Frame<P>> for Grey<P> {
    fn len(&self) -> usize {
        self.len
    }

    fn get(&self, n: usize) -> Arc<Frame<P>> {
        let mut asked = self.asked.lock().unwrap();
        *asked = Some(asked.map_or((n, n), |(first, last)| (first.min(n), last.max(n))));
        self.frame.clone()
    }
}

/// La chaîne que règle `s`, sur un film de cette forme, et ce film.
fn on_grey<P: Pixel>(format: Format, inject: &Inject<P>, s: &Settings) -> Result<(Clip<P>, Arc<Grey<P>>), String> {
    let quiet = Settings { gpu: Graphics::No, settings_text: None, ..s.clone() };
    let mut refusal = String::new();
    for (w, h) in SIZES {
        let fmt = format.with_size(w, h);
        let frame = Arc::new(fmt.blank(P::new(fmt.depth.scale(128))));
        let film = |len| Arc::new(Grey { len, frame: frame.clone(), asked: Mutex::new(None) });
        let clip = |film| Clip { fmt, fps: (25, 1), node: film };
        let source = film(LEN);
        let edi = inject.edi.as_ref().map(|_| clip(film(2 * LEN)));
        match assemble(&clip(source.clone()), &Inject { edi, ..*inject }, &mut Graph::new(quiet.clone())) {
            Ok(out) => return Ok((out, source)),
            Err(why) => refusal = why,
        }
    }
    Err(refusal)
}

/// Pour rendre l'image `n` du film, la première et la dernière qu'elle y lit.
pub fn reads(format: Format, s: &Settings, n: usize) -> Result<Option<(usize, usize)>, String> {
    let (out, film) = on_grey::<u8>(Format { depth: crate::pixel::Depth::EIGHT, ..format }, &Inject::default(), s)?;
    out.get(n);
    let asked = *film.asked.lock().unwrap();
    Ok(asked)
}

/// Ce qu'on demandera à chaque étape de la chaîne.
///
/// Une image de sortie vient de `FPSDivisor` rangs plus loin que la précédente, et les trames vont par deux : le
/// dessin des demandes se répète donc au bout de deux fois ce nombre.
///
/// Un résultat a reçu toutes les siennes quand on a calculé toutes les images qui en dépendent. La marge des flux est
/// le double de ce qui les sépare de lui : il en faut une demie de part et d'autre, et de quoi voir le dessin entier.
pub fn uses<P: Pixel>(format: Format, inject: &Inject<P>, s: &Settings) -> Uses {
    let divisor = s.fps_divisor.max(1) as usize;
    let around = (stream::margin(s.input_type) / 2 + divisor).min(LEN / 2);
    Uses::noted(2 * divisor, || {
        let (out, _) = on_grey(format, inject, s).ok()?;
        let first_of = |n| n * out.len() / LEN;
        (first_of(LEN / 2 - around)..first_of(LEN / 2 + around)).for_each(|n| drop(out.get(n)));
        Some(out.len())
    })
}
