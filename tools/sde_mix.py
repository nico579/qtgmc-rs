"""Le profil d'instructions d'Intel SDE (`sde -mix`), fonction par fonction.

Intel SDE exécute un programme sous émulation et compte les instructions de
chaque bloc de base : un profil exact et reproductible, que la charge de la
machine ne trouble pas. Son rapport donne les blocs les plus exécutés par
adresse ; pour un binaire de la chaîne GNU (MinGW), Pin ne sait pas les
nommer. Ce script les rattache aux fonctions par la table des symboles COFF
que l'exécutable conserve, puis somme les instructions par fonction.

    sde -hsw -mix -top_blocks 400 -omix mix.txt -- EXE ARGUMENTS...
    python -I tools/sde_mix.py mix.txt EXE [N]

Le code mis en ligne compte pour la fonction qui l'accueille. Pour profiler un
seul noyau, examples/kernels_bench.rs accepte --only MAnalyse (par exemple) :
le code des autres noyaux ne s'y mêle plus. N : nombre de blocs détaillés
(40 par défaut).
"""
import bisect
import os
import re
import string
import struct
import sys
from collections import defaultdict


def text_symbols(path):
    """(adresse relative, nom) des symboles de fonction de la section .text."""
    b = open(path, "rb").read()
    pe = struct.unpack_from("<I", b, 0x3C)[0]
    _, nsec, _, symptr, nsym, optsz, _ = struct.unpack_from("<HHIIIHH", b, pe + 4)
    sections = [struct.unpack_from("<8sIIII", b, pe + 24 + optsz + 40 * i) for i in range(nsec)]
    strtab = symptr + 18 * nsym
    syms = []
    i = 0
    while i < nsym:
        name, value, secno, _, cls, naux = struct.unpack_from("<8sIhHBB", b, symptr + 18 * i)
        if name[:4] == b"\0\0\0\0":
            off = strtab + struct.unpack_from("<I", name, 4)[0]
            name = b[off:b.index(b"\0", off)]
        else:
            name = name.rstrip(b"\0")
        # Classes 2 et 3 : symboles externes et statiques.
        if secno > 0 and cls in (2, 3) and sections[secno - 1][0].rstrip(b"\0") == b".text":
            syms.append((sections[secno - 1][2] + value, name.decode("latin-1")))
        i += 1 + naux
    return sorted(syms)


def constant(name, code):
    """La valeur d'un paramètre constant : j10 (en hexadécimal), ou BY s'il
    répète celui qui commence à cette place du symbole, comptée en base 62."""
    if code[0] == "B":
        digits = string.digits + string.ascii_lowercase + string.ascii_uppercase
        place = 0
        for c in code[1:]:
            place = 62 * place + digits.index(c)
        code = name[len("_R") + place + len(code[1:2]):].split("_")[0]
    return str(int(code[1:], 16))


def short(name):
    """Les derniers identifiants d'un symbole Rust v0 (_R...), où chacun
    figure en clair, précédé de sa longueur, et ses paramètres constants."""
    crate = re.compile(r"Cs[0-9A-Za-z]*_")  # l'empreinte d'une caisse
    length = re.compile(r"(\d+)_?")
    const = re.compile(r"(?:K(?:j[0-9a-f]+|B[0-9A-Za-z]*)_)+")
    parts, i = [], 0
    while i < len(name):
        if m := crate.match(name, i):
            i = m.end()
            continue
        m = length.match(name, i)
        i = m.end() if m else i + 1
        ident = name[i:i + int(m[1])] if m else ""
        if len(ident) >= 2 and re.fullmatch(r"[A-Za-z_]\w*", ident):
            i += len(ident)
            if m := const.match(name, i):
                ident += "<" + ", ".join(constant(name, c[1:]) for c in m[0].split("_")[:-1]) + ">"
                i = m.end()
            parts.append(ident)
    return "::".join(parts[-3:]) if parts else name[:60]


def main():
    mix, exe = sys.argv[1], sys.argv[2]
    detail = int(sys.argv[3]) if len(sys.argv) > 3 else 40
    syms = text_symbols(exe)
    addrs = [a for a, _ in syms]

    def func(rva):
        k = bisect.bisect_right(addrs, rva) - 1
        return short(syms[k][1]) if k >= 0 else "?"

    txt = open(mix, encoding="utf-8", errors="replace").read()
    top = txt[txt.index("# EMIT_TOP_BLOCK_STATS FOR TID 0"):]
    top = top[:top.index("# END_TOP_BLOCK_STATS")]
    image = re.search(re.escape(os.path.basename(exe)) + r"\s+([0-9a-f]+)\s+([0-9a-f]+)", txt)
    if not image:
        sys.exit(f"{os.path.basename(exe)} n'apparaît pas dans les images du rapport")
    base = int(image.group(1), 16)
    total = int(re.search(r"(\d+) TOTAL", txt).group(1))
    per = defaultdict(int)
    rows = []
    for m in re.finditer(r"BLOCK:\s+(\d+)\s+PC: ([0-9a-f]+)\s+ICOUNT:\s+(\d+)\s+EXECUTIONS:\s+(\d+)", top):
        rva, count, runs = int(m.group(2), 16) - base, int(m.group(3)), int(m.group(4))
        f = func(rva)
        per[f] += count
        rows.append((int(m.group(1)), rva, count, runs, f))
    print(f"total {total} instructions ; blocs listés : {sum(r[2] for r in rows) / total:.1%}")
    for f, count in sorted(per.items(), key=lambda x: -x[1]):
        print(f"  {count / total:6.1%}  {f}")
    print()
    for block, rva, count, runs, f in rows[:detail]:
        print(f"  bloc {block:3} rva {rva:#8x} {count / total:6.2%} exéc {runs:9} "
              f"({count // max(runs, 1):3} instr)  {f}")


if __name__ == "__main__":
    main()
