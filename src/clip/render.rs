//! Le rendu : calculer plusieurs images à la fois, et les remettre dans l'ordre.
//!
//! On en garde `requests` en calcul, comme vspipe. Dès que la plus ancienne est remise, une autre part
//! à sa suite, sans attendre la plus lente d'un lot.
//!
//! Un fil calcule quelques images de suite. Il réemploie ainsi ce qu'il vient de calculer pour la
//! précédente, et travaille loin des autres : sur des images voisines, deux fils auraient sans cesse
//! besoin des mêmes vecteurs, et l'un attendrait l'autre.
//!
//! En revanche, une image ne se partage jamais entre plusieurs fils. Celui qui la tient, en attendant
//! ses aides, pourrait se voir confier un travail qui la demande, et s'attendrait lui-même.

use super::Clip;
use crate::pixel::Pixel;
use crate::plane::Frame;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

/// Une image, ou la panique du filtre qui la calculait.
type Computed<P> = thread::Result<Arc<Frame<P>>>;

/// Une image lancée : son clip, et par où elle arrivera.
struct Launched<P> {
    clip: Clip<P>,
    frame: Receiver<Computed<P>>,
}

/// Combien d'images calculer à la fois, quand on n'en dit rien : deux par fil, mais 24 au plus. Avec davantage,
/// les étapes oublieraient des résultats qu'on va leur redemander (`MOST`, dans `node`).
///
/// Un programme de 32 bits n'a que 2 Go, qu'il partage avec l'hôte et ses codecs. On s'y tient à huit : une cassette
/// prend alors 170 Mo quel que soit le processeur, au lieu de 500 quand il a douze fils.
pub fn usual_requests() -> usize {
    let most = if cfg!(target_pointer_width = "32") { 8 } else { 24 };
    (2 * rayon::current_num_threads()).min(most)
}

impl<P: Pixel> Clip<P> {
    /// Calcule toutes les images, et les remet à `sink` dans l'ordre, jusqu'à ce qu'il échoue.
    pub fn render<E>(&self, requests: usize, mut sink: impl FnMut(&Frame<P>) -> Result<(), E>) -> Result<(), E> {
        let jobs = (0..self.len()).map(|n| Ok((self.clone(), n)));
        render_jobs(jobs, requests, |_, frame| sink(frame))
    }
}

/// `render`, pour des images qui viennent de clips différents, dans l'ordre où `jobs` les donne.
///
/// `jobs` n'est tiré que lorsqu'une place se libère. Il peut donc attendre l'entrée, ou construire un
/// autre clip, pendant que les images déjà lancées se calculent : c'est ainsi que `stream` passe du
/// corps d'un flux à sa fin. Une image d'un autre clip attend que toutes celles du précédent soient
/// remises, afin que leurs mémoires ne se remplissent jamais ensemble.
///
/// Une erreur de `jobs` arrête les lancements : on remet les images déjà lancées, puis on la rend.
pub fn render_jobs<P: Pixel, E>(
    jobs: impl Iterator<Item = Result<(Clip<P>, usize), E>>,
    requests: usize,
    mut sink: impl FnMut(&Clip<P>, &Frame<P>) -> Result<(), E>,
) -> Result<(), E> {
    let requests = requests.max(1);
    let in_a_row = (requests / rayon::current_num_threads()).max(1);
    let mut jobs = jobs.peekable();
    let mut launched: VecDeque<Launched<P>> = VecDeque::new();
    loop {
        while launched.len() < requests {
            let mut batch = Vec::new();
            while batch.len() < in_a_row {
                let last = launched.back().map(|last| &last.clip.node);
                let same_clip = |clip: &Clip<P>| last.is_none_or(|last| Arc::ptr_eq(last, &clip.node));
                let next = jobs.next_if(|job| job.as_ref().is_ok_and(|(clip, _)| same_clip(clip)));
                let Some(Ok((clip, n))) = next else { break };
                let (to, frame) = channel();
                batch.push((clip.clone(), n, to));
                launched.push_back(Launched { clip, frame });
            }
            if batch.is_empty() {
                break;
            }
            rayon::spawn(move || compute(batch));
        }
        let Some(first) = launched.pop_front() else { break };
        match first.frame.recv().expect("une image lancée arrive toujours") {
            Ok(frame) => sink(&first.clip, &frame)?,
            // La panique remonte à celui qui demandait les images, au lieu d'arrêter le programme.
            Err(panic) => resume_unwind(panic),
        }
    }
    // Il ne reste rien, sinon l'erreur sur laquelle on s'est arrêté.
    jobs.next().map_or(Ok(()), |job| job.map(drop))
}

/// Calcule des images l'une après l'autre, jusqu'à la première panique, ou tant qu'on les attend.
fn compute<P: Pixel>(batch: Vec<(Clip<P>, usize, Sender<Computed<P>>)>) {
    for (clip, n, to) in batch {
        let frame = catch_unwind(AssertUnwindSafe(|| clip.get(n)));
        let failed = frame.is_err();
        if to.send(frame).is_err() || failed {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::Format;
    use crate::pixel::Depth;
    use std::convert::Infallible;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    const FMT: Format = Format { w: 4, h: 2, ssx: 1, ssy: 0, planes: 3, depth: Depth::EIGHT };

    /// Un clip de `len` images, dont les pixels de chacune valent son rang plus `first`.
    fn numbered(len: usize, first: u8, before: impl Fn(usize) + Send + Sync + 'static) -> Clip {
        Clip::new(FMT, (25, 1), len, move |n| {
            before(n);
            FMT.blank(first + n as u8)
        })
    }

    fn value(frame: &Frame) -> u8 {
        frame.planes[0].get(0, 0)
    }

    #[test]
    fn frames_come_in_order() {
        for (len, requests) in [(37, 1), (37, 3), (37, 8), (37, 16), (37, 100), (1, 4), (0, 4)] {
            let mut seen = vec![];
            let Ok(()) = numbered(len, 0, |_| {}).render(requests, |frame| {
                seen.push(usize::from(value(frame)));
                Ok::<_, Infallible>(())
            });
            assert_eq!(seen, (0..len).collect::<Vec<_>>(), "{requests} requêtes");
        }
    }

    /// La panique d'un filtre remonte à celui qui rend, au lieu de bloquer le rendu ou d'arrêter le
    /// programme.
    #[test]
    fn a_panic_reaches_the_caller() {
        let clip = numbered(20, 0, |n| assert!(n != 11, "l'image onze échoue"));
        let result = catch_unwind(AssertUnwindSafe(|| clip.render(4, |_| Ok::<_, ()>(()))));
        let panic = result.expect_err("la panique devait remonter");
        assert!(panic.downcast_ref::<&str>().is_some_and(|message| message.contains("onze")));
    }

    /// Le clip suivant ne commence qu'une fois remises toutes les images du précédent.
    #[test]
    fn two_clips_never_compute_together() {
        let done = Arc::new(AtomicUsize::new(0));
        let counter = done.clone();
        let a = numbered(10, 0, move |n| {
            // Les dernières images traînent : sans attente, `b` commencerait.
            if n >= 7 {
                thread::sleep(Duration::from_millis(30));
            }
            counter.fetch_add(1, Ordering::SeqCst);
        });
        let b = numbered(10, 100, move |_| {
            assert_eq!(done.load(Ordering::SeqCst), 10, "b a commencé avant la fin de a");
        });
        let jobs = [a, b].into_iter().flat_map(|clip| (0..10).map(move |n| Ok::<_, Infallible>((clip.clone(), n))));
        let mut seen = vec![];
        let Ok(()) = render_jobs(jobs, 4, |_, frame| {
            seen.push(value(frame));
            Ok(())
        });
        assert_eq!(seen, (0..10).chain(100..110).collect::<Vec<u8>>());
    }

    /// Une erreur arrête les lancements, mais les images déjà lancées sont remises.
    #[test]
    fn an_error_comes_after_the_frames_before_it() {
        let clip = numbered(10, 0, |_| {});
        let jobs = (0..10).map(|n| if n < 5 { Ok((clip.clone(), n)) } else { Err("fini") });
        let mut seen = vec![];
        let result = render_jobs(jobs, 3, |_, frame| {
            seen.push(value(frame));
            Ok(())
        });
        assert_eq!((result, seen), (Err("fini"), vec![0, 1, 2, 3, 4]));
        // Une erreur de `sink` arrête tout aussitôt.
        assert_eq!(clip.render(3, |frame| if value(frame) < 2 { Ok(()) } else { Err(value(frame)) }), Err(2));
    }
}
