//! Les images de l'hôte.
//!
//! Elles sont en couleurs, et rangées de bas en haut : la première ligne en mémoire est la dernière de l'image. Pour
//! une vidéo entrelacée cela compte, car s'y tromper échangerait les trames.

use super::api::{EffectSuite, Handle, OK, PropertySuite, Props};
use super::colour::{Matrix, Sample, halve, widen};
use qtgmc::clip::Format;
use qtgmc::pixel::{self, Pixel};
use qtgmc::plane::{Frame, Plane};
use std::ptr::{null, null_mut};
use std::slice::{from_raw_parts, from_raw_parts_mut};

/// Comment l'hôte range un nombre.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Depth {
    Byte,
    Short,
    Float,
}

/// La place et la forme d'une image : deux images qui ont la même se correspondent pixel à pixel.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout {
    left: i32,
    bottom: i32,
    pub w: usize,
    pub h: usize,
    depth: Depth,
    /// Trois couleurs, et parfois l'opacité.
    channels: usize,
}

/// Ce que reçoit QTGMC : un point de chroma pour deux de luma, comme dans presque toutes les vidéos entrelacées.
pub const FORMAT: Format = Format { w: 0, h: 0, ssx: 1, ssy: 0, planes: 3, depth: pixel::Depth::EIGHT };

impl Layout {
    /// La forme des images qu'on tire de celles de l'hôte, à la profondeur près. Une largeur impaire ne se partage pas
    /// en deux : on y garde toute la chroma.
    pub fn format(&self) -> Format {
        Format { ssx: u32::from(self.w.is_multiple_of(2)), ..FORMAT }.with_size(self.w, self.h)
    }

    /// L'hôte range-t-il ses couleurs sur huit bits ?
    pub fn is_byte(&self) -> bool {
        self.depth == Depth::Byte
    }
}

/// Une image prêtée par l'hôte, et rendue dès qu'on la lâche.
pub struct Image<'a> {
    effect: &'a EffectSuite,
    set: Handle,
    pub layout: Layout,
    /// La ligne du bas, et de combien d'octets on avance pour monter d'une.
    data: *mut u8,
    row_bytes: isize,
}

impl Drop for Image<'_> {
    fn drop(&mut self) {
        // SAFETY : l'image vient de `clip_get_image`, et on ne la rend qu'une fois.
        unsafe { (self.effect.clip_release_image)(self.set) };
    }
}

impl<'a> Image<'a> {
    /// L'image que montre `clip` à l'instant `time`, ou rien s'il n'en a pas.
    pub fn of(effect: &'a EffectSuite, property: &'a PropertySuite, clip: Handle, time: f64) -> Option<Image<'a>> {
        let mut set = null_mut();
        // SAFETY : un clip de cet hôte ; sans région demandée, l'image est entière.
        let status = unsafe { (effect.clip_get_image)(clip, time, null(), &mut set) };
        if status != OK || set.is_null() {
            return None;
        }
        let props = Props { suite: property, set };
        let [left, bottom, right, top] = [0, 1, 2, 3].map(|i| props.int(c"OfxImagePropBounds", i).unwrap_or(0));
        let depth = match props.text(c"OfxImageEffectPropPixelDepth").as_deref() {
            Some("OfxBitDepthByte") => Some(Depth::Byte),
            Some("OfxBitDepthShort") => Some(Depth::Short),
            Some("OfxBitDepthFloat") => Some(Depth::Float),
            _ => None,
        };
        let channels = match props.text(c"OfxImageEffectPropComponents").as_deref() {
            Some("OfxImageComponentRGB") => 3,
            Some("OfxImageComponentRGBA") => 4,
            _ => 0,
        };
        let (w, h) = (right.saturating_sub(left).max(0) as usize, top.saturating_sub(bottom).max(0) as usize);
        let layout = Layout { left, bottom, w, h, depth: depth.unwrap_or(Depth::Byte), channels };
        let data = props.pointer(c"OfxImagePropData").unwrap_or(null_mut()).cast();
        let row_bytes = props.int(c"OfxImagePropRowBytes", 0).unwrap_or(0) as isize;
        // On la tient déjà : si elle ne convient pas, la lâcher la rendra.
        let image = Image { effect, set, layout, data, row_bytes };
        let size = match layout.depth {
            Depth::Byte => 1,
            Depth::Short => 2,
            Depth::Float => 4,
        };
        let aligned = (data as usize).is_multiple_of(size) && row_bytes.unsigned_abs().is_multiple_of(size);
        let whole = row_bytes.unsigned_abs() >= w * channels * size;
        (depth.is_some() && channels > 0 && w > 0 && h > 0 && !data.is_null() && aligned && whole).then_some(image)
    }

    /// L'image en YUV, ses lignes remises de haut en bas.
    pub fn read<P: Pixel>(&self, matrix: &Matrix) -> Frame<P> {
        match (self.layout.depth, self.layout.channels) {
            (Depth::Byte, 3) => self.read_as::<P, u8, 3>(matrix),
            (Depth::Byte, _) => self.read_as::<P, u8, 4>(matrix),
            (Depth::Short, 3) => self.read_as::<P, u16, 3>(matrix),
            (Depth::Short, _) => self.read_as::<P, u16, 4>(matrix),
            (Depth::Float, 3) => self.read_as::<P, f32, 3>(matrix),
            (Depth::Float, _) => self.read_as::<P, f32, 4>(matrix),
        }
    }

    /// Écrit ici l'image `from`, avec les couleurs de `frame` si on en donne une, et son opacité dans tous les cas.
    pub fn write<P: Pixel>(&self, from: &Image, frame: Option<(&Frame<P>, &Matrix)>) -> Result<(), String> {
        let (a, b) = (&self.layout, &from.layout);
        if (a.depth, a.channels) != (b.depth, b.channels) {
            return Err("the output is not in the format of the source".into());
        }
        match (a.depth, a.channels) {
            (Depth::Byte, 3) => self.write_as::<P, u8, 3>(from, frame),
            (Depth::Byte, _) => self.write_as::<P, u8, 4>(from, frame),
            (Depth::Short, 3) => self.write_as::<P, u16, 3>(from, frame),
            (Depth::Short, _) => self.write_as::<P, u16, 4>(from, frame),
            (Depth::Float, 3) => self.write_as::<P, f32, 3>(from, frame),
            (Depth::Float, _) => self.write_as::<P, f32, 4>(from, frame),
        }
        Ok(())
    }

    fn read_as<P: Pixel, S: Sample, const N: usize>(&self, matrix: &Matrix) -> Frame<P> {
        let (format, h) = (self.layout.format(), self.layout.h);
        let (w, chroma_w) = (format.w, format.plane_dims(1).0);
        let [mut y, mut u, mut v] = [w, chroma_w, chroma_w].map(|w| vec![P::default(); w * h]);
        let (mut wide_u, mut wide_v) = (vec![P::default(); w], vec![P::default(); w]);
        let rows = y.chunks_exact_mut(w).zip(u.chunks_exact_mut(chroma_w)).zip(v.chunks_exact_mut(chroma_w));
        for (line, ((y, u), v)) in rows.enumerate() {
            let from = self.row(h - 1 - line);
            if chroma_w == w {
                matrix.read_row::<P, S, N>(from, [y, u, v]);
            } else {
                matrix.read_row::<P, S, N>(from, [y, &mut wide_u, &mut wide_v]);
                halve(&wide_u, u);
                halve(&wide_v, v);
            }
        }
        let planes = [(w, y), (chroma_w, u), (chroma_w, v)];
        Frame { planes: planes.into_iter().map(|(w, plane)| Plane::from_vec(w, h, plane)).collect() }
    }

    fn write_as<P: Pixel, S: Sample, const N: usize>(&self, from: &Image, frame: Option<(&Frame<P>, &Matrix)>) {
        let (to, of) = (&self.layout, &from.layout);
        // D'ordinaire les deux images se superposent. Sinon, on n'écrit que là où la source a des pixels.
        let left = to.left.max(of.left);
        let right = (to.left + to.w as i32).min(of.left + of.w as i32).max(left);
        let columns = |layout: &Layout| (left - layout.left) as usize..(right - layout.left) as usize;
        let samples = |layout: &Layout| columns(layout).start * N..columns(layout).end * N;
        let (mut u, mut v) = (vec![P::default(); of.w], vec![P::default(); of.w]);
        for row in 0..to.h {
            let out = self.row_mut::<S>(row);
            out.fill(S::default());
            let row = to.bottom + row as i32 - of.bottom;
            if left == right || !(0..of.h as i32).contains(&row) {
                continue;
            }
            let out = &mut out[samples(to)];
            out.copy_from_slice(&from.row::<S>(row as usize)[samples(of)]);
            if let Some((frame, matrix)) = frame {
                let line = of.h - 1 - row as usize;
                for (chroma, wide) in frame.planes[1..].iter().zip([&mut u, &mut v]) {
                    let from = chroma.row(line);
                    if from.len() == wide.len() { wide.copy_from_slice(from) } else { widen(from, wide) }
                }
                let luma = &frame.planes[0].row(line)[columns(of)];
                matrix.write_row::<P, S, N>([luma, &u[columns(of)], &v[columns(of)]], out);
            }
        }
    }

    /// La ligne `row`, comptée de bas en haut.
    fn row<S: Sample>(&self, row: usize) -> &[S] {
        let count = self.layout.w * self.layout.channels;
        // SAFETY : `of` a vérifié que l'image tient dans ses lignes, et que les nombres y sont à leur place.
        unsafe { from_raw_parts(self.data.offset(row as isize * self.row_bytes).cast(), count) }
    }

    #[allow(clippy::mut_from_ref)] // La mémoire est à l'hôte ; seule l'image de sortie s'écrit, une ligne à la fois.
    fn row_mut<S: Sample>(&self, row: usize) -> &mut [S] {
        let count = self.layout.w * self.layout.channels;
        // SAFETY : comme pour `row`.
        unsafe { from_raw_parts_mut(self.data.offset(row as isize * self.row_bytes).cast(), count) }
    }
}
