//! Écrire du texte sur les images : text.Text de VapourSynth R76, dont QTGMC se sert pour montrer ses
//! réglages (ShowSettings).
//!
//! Chaque caractère remplit une case de 8 pixels sur 16, l'encre claire sur un fond sombre, sans
//! couleur. Le texte commence à 16 pixels du coin en haut à gauche. Il passe à la ligne avant de toucher
//! le bord droit, au milieu d'un mot s'il le faut, et ce qui dépasserait le bas de l'image est omis.

use crate::clip::{Clip, Format};
use crate::font::{CHARACTER_HEIGHT, CHARACTER_WIDTH, FONT_BITMAP};
use crate::pixel::Pixel;
use crate::plane::Frame;

/// Ce qu'on laisse entre le texte et les bords de l'image.
const MARGIN: usize = 16;

/// L'encre et le fond, en niveaux de 8 bits.
const INK: i32 = 235;
const PAPER: i32 = 16;

/// Le même texte, écrit sur chaque image de `c`.
pub fn text<P: Pixel>(c: &Clip<P>, text: &str) -> Result<Clip<P>, String> {
    let fmt = c.fmt;
    let (least_w, least_h) = (2 * MARGIN + CHARACTER_WIDTH, 2 * MARGIN + CHARACTER_HEIGHT);
    if fmt.w < least_w || fmt.h < least_h {
        return Err(format!("Text: frame size must be at least {least_w}x{least_h} pixels."));
    }
    let columns = (fmt.w - 2 * MARGIN) / CHARACTER_WIDTH;
    let rows = (fmt.h - 2 * MARGIN) / CHARACTER_HEIGHT;
    let lines = layout(text, columns, rows);
    Ok(c.map(move |frame| {
        let mut frame = frame.clone();
        for (line, y) in lines.iter().zip((MARGIN..).step_by(CHARACTER_HEIGHT)) {
            for (&character, x) in line.iter().zip((MARGIN..).step_by(CHARACTER_WIDTH)) {
                write(&mut frame, fmt, character, (x, y));
            }
        }
        frame
    }))
}

/// Les lignes du texte, coupées à `columns` caractères, et `rows` au plus. Chaque caractère y est son
/// rang dans la police.
fn layout(text: &str, columns: usize, rows: usize) -> Vec<Vec<u8>> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let line: Vec<u8> = line.bytes().map(rank).collect();
        if line.is_empty() {
            lines.push(line);
        } else {
            lines.extend(line.chunks(columns).map(<[u8]>::to_vec));
        }
    }
    lines.truncate(rows);
    lines
}

/// Le rang d'un caractère dans la police. Elle n'a ni les caractères de contrôle, ni cinq autres, qui
/// deviennent des soulignés ; ceux qui suivent un absent avancent d'autant.
fn rank(code: u8) -> u8 {
    match code {
        0..32 | 129 | 141 | 143 | 144 | 157 => b'_',
        158.. => code - 5,
        145.. => code - 4,
        142.. => code - 2,
        130.. => code - 1,
        _ => code,
    }
}

/// Écrit un caractère dans la case qui commence en (x, y).
fn write<P: Pixel>(frame: &mut Frame<P>, fmt: Format, character: u8, (x, y): (usize, usize)) {
    let [ink, paper] = [INK, PAPER].map(|level| P::new(fmt.depth.scale(level)));
    let gray = P::new(fmt.depth.neutral());
    let glyph = &FONT_BITMAP[usize::from(character) * CHARACTER_HEIGHT..][..CHARACTER_HEIGHT];
    let luma = &mut frame.planes[0].data_mut()[y * fmt.w..];
    for (row, bits) in luma.chunks_exact_mut(fmt.w).zip(glyph) {
        for (i, pixel) in row[x..][..CHARACTER_WIDTH].iter_mut().enumerate() {
            *pixel = if bits & (0x80 >> i) != 0 { ink } else { paper };
        }
    }
    for chroma in &mut frame.planes[1..] {
        let w = chroma.w;
        let rows = chroma.data_mut()[(y >> fmt.ssy) * w..].chunks_exact_mut(w);
        for row in rows.take(CHARACTER_HEIGHT >> fmt.ssy) {
            row[x >> fmt.ssx..][..CHARACTER_WIDTH >> fmt.ssx].fill(gray);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixel::Depth;

    #[test]
    fn characters_missing_from_the_font_are_underlined() {
        assert_eq!([9, b'a', 129, 130, 141, 142, 144, 145, 157, 158, 255].map(rank), [
            b'_', b'a', b'_', 129, b'_', 140, b'_', 141, b'_', 153, 250
        ]);
    }

    #[test]
    fn lines_wrap_and_stop_at_the_bottom() {
        let text = "abcdefghij\n\nxy";
        assert_eq!(layout(text, 4, 3), [&b"abcd"[..], b"efgh", b"ij"]);
        assert_eq!(layout(text, 4, 6), [&b"abcd"[..], b"efgh", b"ij", b"", b"xy"]);
        assert_eq!(layout("a\r\nb\rc\td\r", 4, 6), [&b"a"[..], b"b", b"c_d", b""]);
    }

    /// Un « L » au milieu d'une image en 4:2:0 : seule sa case change.
    #[test]
    fn a_character_fills_its_cell() {
        a_character_fills_its_cell_on::<u8>(8);
        a_character_fills_its_cell_on::<u16>(10);
    }

    fn a_character_fills_its_cell_on<P: Pixel>(bits: u32) {
        let depth = Depth::new(bits).unwrap();
        let [back, ink, paper, gray] = [77, INK, PAPER, 128].map(|level| P::new(depth.scale(level)));
        let fmt = Format { w: 48, h: 48, ssx: 1, ssy: 1, planes: 3, depth };
        let clip = Clip::from_frames(fmt, (25, 1), vec![fmt.blank(back)]);
        let frame = text(&clip, "L").unwrap().get(0);
        let inside = |p: usize, x: usize, y: usize| {
            let (w, h) = if p == 0 { (8, 16) } else { (4, 8) };
            let first = if p == 0 { 16 } else { 8 };
            (first..first + w).contains(&x) && (first..first + h).contains(&y)
        };
        for (p, plane) in frame.planes.iter().enumerate() {
            for y in 0..plane.h {
                for (x, &v) in plane.row(y).iter().enumerate() {
                    let right = match (inside(p, x, y), p) {
                        (false, _) => v == back,
                        (true, 0) => v == ink || v == paper,
                        (true, _) => v == gray,
                    };
                    assert!(right, "{bits} bits, plan {p}, ({x}, {y}) : {v:?}");
                }
            }
        }
        assert!(frame.planes[0].data.contains(&ink));
    }
}
