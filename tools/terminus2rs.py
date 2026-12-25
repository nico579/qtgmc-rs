"""Extrait la police de text.Text de VapourSynth (ter-116n.h, Terminus 8x16)
en un tableau Rust.

Usage : python -I tools/terminus2rs.py ter-116n.h src/font.rs

L'en-tête décrit chaque ligne d'un caractère par un motif de huit signes,
« X » pour un pixel allumé et « _ » pour un pixel éteint, le premier signe
étant le bit de poids fort. On garde l'ordre du tableau __font_bitmap__ :
251 caractères de 16 lignes. Les codes 129, 141, 143, 144 et 157 y manquent ;
sanitise_text, dans textfilter.cpp, décale les codes qui les suivent.
"""
import re
import sys

HEADER = '''\
//! La police de text.Text de VapourSynth R76 (src/core/ter-116n.h) :
//! Terminus 8x16, 251 caractères. Fichier produit par
//! tools/terminus2rs.py ; ne pas le modifier à la main.
//!
//! Copyright (c) 2012 Dimitar Toshkov Zhekov,
//! with Reserved Font Name "Terminus Font".
//!
//! This Font Software is licensed under the SIL Open Font License,
//! Version 1.1 (src/ter-116n.ofl.txt). This license is also available with
//! a FAQ at: http://scripts.sil.org/OFL

pub const CHARACTER_WIDTH: usize = {w};
pub const CHARACTER_HEIGHT: usize = {h};

/// La ligne y du caractère c est l'octet `FONT_BITMAP[c * 16 + y]`, son bit 7
/// étant le pixel de gauche.
pub static FONT_BITMAP: [u8; {n}] = [
'''


def main():
    src, out = sys.argv[1], sys.argv[2]
    text = open(src, encoding="utf-8").read()
    w = int(re.search(r"const int character_width = (\d+);", text).group(1))
    h = int(re.search(r"const int character_height = (\d+);", text).group(1))
    start = text.index("__font_bitmap__[] = {")
    end = text.index("};", start)
    rows = re.findall(r"^\t([_X]{8}),$", text[start:end], re.M)
    assert (w, h) == (8, 16), (w, h)
    assert len(rows) == 251 * h, len(rows)
    values = [int(r.replace("X", "1").replace("_", "0"), 2) for r in rows]
    lines = [HEADER.format(w=w, h=h, n=len(values))]
    for c in range(len(values) // h):
        row = ", ".join(f"0x{v:02x}" for v in values[c * h:(c + 1) * h])
        lines.append(f"    {row}, // {c}\n")
    lines.append("];\n")
    open(out, "w", encoding="utf-8", newline="\n").write("".join(lines))


main()
