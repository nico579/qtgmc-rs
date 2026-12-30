"""Écrit src/fftw/codelets.rs : les codelets de FFTW 3.3.10 dont le port se sert, en Rust.

Usage : python -I tools/codelet2rs.py fftw-3.3.10 src/fftw/codelets.rs

Un codelet est une petite transformée de Fourier, déroulée opération par opération, sans une
boucle. FFTW ne les écrit pas à la main : un programme, genfft, les produit en C. Cet outil relit
ce C et le récrit en Rust, affectation par affectation et sous les mêmes noms, pour qu'on puisse
poser les deux textes côte à côte. Les mêmes opérations dans le même ordre font les mêmes
arrondis, et c'est tout ce qu'on demande.

Chaque fichier de FFTW contient deux calculs : l'un pour les processeurs où un produit et une
somme se font d'une seule instruction (FMA), l'autre, après `#else`, pour ceux où il en faut deux.
La DLL de la référence a pris partout le second, et c'est lui qu'on traduit.

Les codelets scalaires (`SCALAR`) calculent sur des nombres réels, une transformée à la fois, et
arrondissent chaque produit et chaque somme. Leur nom dit ce qu'ils font :

- e10_n, le DCT, et r2cf_n, la transformée d'une suite de réels, deviennent
  `fn nom(x: &[f32], y: &mut [f32])`. Pour r2cf, y est rangé à la façon de FFTW, qu'il nomme
  « halfcomplex » : y[k] est la partie réelle du terme k, y[n - k] sa partie imaginaire ;
- r2cfII_n est la même, décalée d'un demi-échantillon. Aucun terme n'y est réel, et les parties
  imaginaires descendent d'une case : celle du terme k est en y[n - 1 - k] ;
- r2cb_n est l'inverse de r2cf_n : `fn nom(y: &[f32], x: &mut [f32])`. Il ne lit pas y[n], la
  partie imaginaire du dernier terme, qui est nulle ;
- r2cf_16, r2cf_32 et leurs inverses servent aussi aux débruiteurs, qui mènent plusieurs blocs de front :
  ils calculent sur un type `V: Lanes`, un nombre ou plusieurs, au lieu de f32 (src/simd/lanes.rs) ;
- hf2_n, une passe de Cooley-Tukey, devient `fn nom(cr: &mut [f32], ci: &mut [f32], w: &[f32])` :
  un seul tour de sa boucle, sur les r valeurs cr[k] et ci[k], récrites sur place, avec les
  facteurs w de ce tour.

Les codelets vectoriels (`AVX2` et `AVX`) sont des transformées de nombres complexes. Ils calculent
sur des registres, où FFTW range côte à côte les nombres de plusieurs transformées. Mais aucune de
leurs opérations ne mêle deux voisins : chaque transformée se calcule comme si elle était seule.
Un registre devient donc un nombre complexe, et le codelet
`fn nom(x: &[Complex<V>; n], y: &mut [Complex<V>; n])`. Même après `#else`, ils demandent quelques
multiplications-additions, VFMA, VFNMS et VFMS : en AVX2, ce sont des instructions, qui
n'arrondissent qu'une fois ; en AVX, un produit puis une somme (simd-avx2-128.h, simd-avx.h).

Reste un piège. La DLL a été compilée par GCC. Là où le processeur a l'instruction, GCC fusionne de
lui-même un produit avec les additions qui l'emploient, sans le dire (-ffp-contract=fast, son
réglage par défaut). Dans n1fv_16, le code machine, lu avec le désassembleur capstone, compte douze
multiplications-additions quand la source n'en écrit que quatre. `contract` refait donc cette
fusion pour les codelets d'AVX2, génériques en `F: Fma`, la façon de n'arrondir qu'une fois.
"""
import re
import sys

SCALAR = [
    "rdft/scalar/r2r/e10_8.c",
    "rdft/scalar/r2cf/r2cf_4.c",
    "rdft/scalar/r2cf/r2cf_8.c",
    "rdft/scalar/r2cf/r2cf_16.c",
    "rdft/scalar/r2cf/r2cf_32.c",
    "rdft/scalar/r2cf/r2cfII_8.c",
    "rdft/scalar/r2cf/r2cfII_16.c",
    "rdft/scalar/r2cf/hf2_8.c",
    "rdft/scalar/r2cf/hf2_16.c",
    "rdft/scalar/r2cb/r2cb_16.c",
    "rdft/scalar/r2cb/r2cb_32.c",
]
# Ceux qui se calculent sur plusieurs blocs de front.
LANES = ("r2cf_16", "r2cf_32", "r2cb_16", "r2cb_32")
AVX2 = [
    "dft/simd/common/n1fv_3.c",
    "dft/simd/common/n1fv_16.c",
    "dft/simd/common/n1fv_32.c",
    "dft/simd/common/n1bv_3.c",
    "dft/simd/common/n1bv_5.c",
    "dft/simd/common/n1bv_16.c",
    "dft/simd/common/n1bv_32.c",
]
AVX = ["dft/simd/common/n1fv_5.c"]

HEADER = """\
//! Les codelets de FFTW 3.3.10 dont le port se sert. @generated par tools/codelet2rs.py
//!
//! Un codelet est une petite transformée de Fourier, déroulée opération par opération. Aucun
//! n'est écrit à la main : dans FFTW, un programme les produit, qui cherche le calcul le plus
//! court (Matteo Frigo, « A Fast Fourier Transform Compiler », 1999). Il n'y a donc rien à y
//! lire, pas plus que dans la sortie d'un compilateur. L'outil les a traduits de C en Rust mot
//! pour mot, et il explique comment ; les essais de `dct` et de `dft` vérifient que leurs
//! réponses sont celles de FFTW, au bit près.
//!
//! Ne pas modifier ce fichier à la main. Pour le refaire :
//!
//! ```text
//! python -I tools/codelet2rs.py fftw-3.3.10 src/fftw/codelets.rs
//! ```
//!
//! Copyright (c) 2003, 2007-14 Matteo Frigo
//! Copyright (c) 2003, 2007-14 Massachusetts Institute of Technology
//! (GNU GPL, version 2 ou ultérieure)

// L'écriture du C est gardée, pour qu'on puisse comparer : les noms des variables, leurs
// déclarations en tête de bloc, les constantes avec tous leurs chiffres.
#![allow(
    non_snake_case,
    clippy::approx_constant,
    clippy::excessive_precision,
    clippy::needless_late_init,
    clippy::unreadable_literal
)]

use super::complex::*;
use crate::fma::Fma;
use crate::simd::Lanes;
"""


def split_args(s, start):
    """Lit les arguments d'un appel dont la parenthèse ouvrante est en start."""
    depth, args, cur = 0, [], ""
    for k in range(start, len(s)):
        c = s[k]
        if c == "(":
            depth += 1
            if depth == 1:
                continue
        elif c == ")":
            depth -= 1
            if depth == 0:
                args.append(cur.strip())
                return args, k + 1
        elif c == "," and depth == 1:
            args.append(cur.strip())
            cur = ""
            continue
        cur += c
    raise ValueError("parenthèse non fermée")


def p(a):
    """Met entre parenthèses un argument qui n'est pas un simple atome."""
    if re.fullmatch(r"[A-Za-z_]\w*|(x|y|cr|ci|w)\[\d+\]", a):
        return a
    return f"({a})"


MACROS = {
    "FMA": lambda a, b, c: f"({p(a)} * {p(b)} + {p(c)})",
    "FMS": lambda a, b, c: f"({p(a)} * {p(b)} - {p(c)})",
    "FNMA": lambda a, b, c: f"(-({p(a)} * {p(b)} + {p(c)}))",
    "FNMS": lambda a, b, c: f"({p(c)} - {p(a)} * {p(b)})",
}


def strip_outer(stmt):
    """`v = (expr);` devient `v = expr;` quand les parenthèses couvrent tout."""
    m = re.fullmatch(r"(\S+) = \((.*)\);", stmt)
    if not m:
        return stmt
    depth = 0
    for c in m.group(2):
        depth += {"(": 1, ")": -1}.get(c, 0)
        if depth < 0:
            return stmt
    return f"{m.group(1)} = {m.group(2)};"


def expand(s):
    pat = re.compile(r"\b(FMA|FMS|FNMA|FNMS)\(")
    while True:
        m = pat.search(s)
        if not m:
            return s
        args, end = split_args(s, m.end() - 1)
        args = [expand(a) for a in args]
        s = s[: m.start()] + MACROS[m.group(1)](*args) + s[end:]


def loop_body(body):
    """Le corps de la boucle du codelet, entre ses accolades."""
    start = body.index("for (")
    brace = body.index("{", start)
    depth = 0
    for k in range(brace, len(body)):
        if body[k] == "{":
            depth += 1
        elif body[k] == "}":
            depth -= 1
            if depth == 0:
                return body[brace + 1 : k]
    raise ValueError("accolade non fermée")


def convert(folder, path):
    """Un codelet scalaire."""
    src = open(f"{folder}/{path}", encoding="utf-8").read()
    body = src[src.index("\n#else") : src.rindex("#endif")]
    m = re.search(r"static void (\w+)\(", body)
    name = m.group(1)
    n = int(re.search(r"_(\d+)$", name).group(1))
    consts = re.findall(r"DK\((KP\w+), \+([0-9.]+)\);", body)
    inner = loop_body(body)
    # Accès mémoire.
    if name.startswith("hf2_"):
        twl = 2 * len(re.findall(r"\{ TW_CEXP, 1, \d+ \}", body))
        subs = [
            (r"\b(cr|ci)\[0\]", r"\1[0]"),
            (r"\b(cr|ci)\[WS\(rs, (\d+)\)\]", r"\1[\2]"),
            (r"\bW\[(\d+)\]", r"w[\1]"),
        ]
        signature = f"pub(super) fn {name}(cr: &mut [f32], ci: &mut [f32], w: &[f32]) {{"
        slices = f"let (cr, ci, w) = (&mut cr[..{n}], &mut ci[..{n}], &w[..{twl}]);"
    else:
        # R2HC : Ci = O + n·os ; R2HCII : Ci = O + (n-1)·os (ioffset de direct-r2c.c).
        ci0 = n - 1 if name.startswith("r2cfII_") else n
        subs = [
            (r"\bI\[0\]", "x[0]"),
            (r"\bI\[WS\(is, (\d+)\)\]", lambda m: f"x[{m.group(1)}]"),
            (r"\bO\[0\]", "y[0]"),
            (r"\bO\[WS\(os, (\d+)\)\]", lambda m: f"y[{m.group(1)}]"),
            (r"\bR0\[0\]", "x[0]"),
            (r"\bR0\[WS\(rs, (\d+)\)\]", lambda m: f"x[{2 * int(m.group(1))}]"),
            (r"\bR1\[0\]", "x[1]"),
            (r"\bR1\[WS\(rs, (\d+)\)\]", lambda m: f"x[{2 * int(m.group(1)) + 1}]"),
            (r"\bCr\[0\]", "y[0]"),
            (r"\bCr\[WS\(csr, (\d+)\)\]", lambda m: f"y[{m.group(1)}]"),
            (r"\bCi\[0\]", f"y[{ci0}]"),
            (r"\bCi\[WS\(csi, (\d+)\)\]", lambda m: f"y[{ci0 - int(m.group(1))}]"),
        ]
        if name.startswith("r2cb_"):
            signature = f"pub(super) fn {name}(y: &[f32], x: &mut [f32]) {{"
            slices = f"let (y, x) = (&y[..{n}], &mut x[..{n}]);"
        else:
            signature = f"pub(super) fn {name}(x: &[f32], y: &mut [f32]) {{"
            slices = f"let (x, y) = (&x[..{n}], &mut y[..{n}]);"
    for a, b in subs:
        inner = re.sub(a, b, inner)
    lanes = name in LANES
    real = "V" if lanes else "f32"
    if lanes:
        signature = "#[inline(always)]\n" + signature.replace(name, name + "<V: Lanes>").replace("[f32]", "[V]")
    out = []
    for stmt in re.split(r"(?<=[;{}])", inner):
        stmt = stmt.strip()
        if not stmt:
            continue
        if stmt.startswith("E "):
            names = [v.strip() for v in stmt[2:-1].split(",")]
            out.append(" ".join(f"let {v}: {real};" for v in names))
        elif stmt in ("{", "}"):
            out.append(stmt)
        else:
            out.append(strip_outer(expand(stmt)))
    left = [s for s in out if re.search(r"\b(I|O|R0|R1|Cr|Ci|WS|W)\b", s)]
    if left:
        raise ValueError(f"{name} : accès non traduits : {left[:3]}")
    lines = [
        f"/// {path}",
        signature,
        "    // Une seule vérification de longueur : les accès suivants en sont dispensés.",
        f"    {slices}",
    ]
    for c, v in consts:
        constant = f"let {c} = V::all({v}_f64 as f32);" if lanes else f"const {c}: f32 = {v}_f64 as f32;"
        lines.append(f"    {constant}")
    ind = 1
    for s in out:
        if s == "}":
            ind -= 1
        lines.append("    " * ind + s)
        if s == "{":
            ind += 1
    lines.append("}")
    return "\n".join(lines) + "\n"


# Les opérations vectorielles de FFTW, nombre complexe par nombre complexe ;
# vfma, vfnms et vfms selon le jeu d'instructions (voir plus haut).
SIMD_OPS = {"VADD": "vadd", "VSUB": "vsub", "VMUL": "vmul", "VBYI": "vbyi", "LDK": "splat"}
FUSED = {"VFMA": "vfma", "VFNMS": "vfnms", "VFMS": "vfms"}


def parse_expr(s, i=0):
    """Une expression d'appels imbriqués : (nœud, position suivante). Un nœud
    est ("call", nom, [arguments]) ou ("atom", texte)."""
    while s[i] == " ":
        i += 1
    m = re.compile(r"[A-Za-z_]\w*(\[\d+\])?").match(s, i)
    name, i = m.group(0), m.end()
    if i < len(s) and s[i] == "(":
        args, i = [], i + 1
        while True:
            node, i = parse_expr(s, i)
            args.append(node)
            while s[i] == " ":
                i += 1
            if s[i] == ",":
                i += 1
                continue
            if s[i] == ")":
                return ("call", name, args), i + 1
    return ("atom", name), i


def show(n):
    return n[1] if n[0] == "atom" else f"{n[1]}({', '.join(show(a) for a in n[2])})"


FUSE = {("vadd", 0): "vfma", ("vadd", 1): "vfma", ("vsub", 1): "vfnms", ("vsub", 0): "vfms"}


def contract(stmts):
    """La contraction de GCC (-ffp-contract=fast avec -mfma ; la passe
    widening_mul, convert_mult_to_fma) sur des instructions `v = expr;`. GCC
    traite les produits dans l'ordre où ils sont définis : un produit écrit en
    ligne l'est juste avant l'instruction qui l'emploie, ses arguments évalués
    de gauche à droite. Un produit dont tous les
    usages sont des opérandes de vadd ou vsub devient, en chacun d'eux, une
    multiplication-addition fusionnée ; une somme ainsi fusionnée n'est plus
    une addition, et l'autre produit qu'elle prenait reste arrondi."""
    trees = []
    for st in stmts:
        m = re.fullmatch(r"(\S+) = (.*);", st)
        trees.append([m.group(1), tolist(parse_expr(m.group(2))[0])] if m else None)
    events = []

    def collect(node):
        if node[0] == "atom":
            return
        for a in node[2]:
            collect(a)
        if node[1] == "vmul":
            events.append(("inline", node))

    for t in trees:
        if not t:
            continue
        root = t[1]
        if root[0] == "call" and root[1] == "vmul" and not t[0].startswith("y["):
            for a in root[2]:
                collect(a)
            events.append(("named", t[0]))
        else:
            collect(root)

    def nodes():
        for t in trees:
            if t:
                stack = [t[1]]
                while stack:
                    n = stack.pop()
                    if n[0] == "call":
                        yield n
                        stack.extend(n[2])

    def parent_of(target):
        for n in nodes():
            for k, a in enumerate(n[2]):
                if a is target:
                    return n, k
        return None, None

    def uses(name):
        found = []
        for n in nodes():
            for k, a in enumerate(n[2]):
                if a[0] == "atom" and a[1] == name:
                    found.append((n, k))
        # Un usage hors de tout appel (v = T;) n'est pas une addition.
        bare = any(t and t[1][0] == "atom" and t[1][1] == name for t in trees)
        return found, bare

    def fuse(par, pos, a, b):
        other = par[2][1 - pos]
        par[1], par[2] = FUSE[(par[1], pos)], [a, b, other]

    dead = set()
    for ev in events:
        if ev[0] == "inline":
            node = ev[1]
            par, pos = parent_of(node)
            if par is not None and par[1] in ("vadd", "vsub"):
                fuse(par, pos, node[2][0], node[2][1])
        else:
            name = ev[1]
            found, bare = uses(name)
            if found and not bare and all(par[1] in ("vadd", "vsub") for par, _ in found):
                for par, pos in found:
                    fuse(par, pos, ["atom", f"{name}_a"], ["atom", f"{name}_b"])
                dead.add(name)
    out = []
    for st, t in zip(stmts, trees):
        if t is None:
            out.append(st)
        elif t[0] in dead:
            a, b = t[1][2]
            out.append(f"{t[0]}_a = {show(a)};")
            out.append(f"{t[0]}_b = {show(b)};")
        else:
            out.append(f"{t[0]} = {show(t[1])};")
    return out, dead


def tolist(n):
    return n if n[0] == "atom" else ["call", n[1], [tolist(a) for a in n[2]]]


def convert_simd(folder, path, isa):
    """Un codelet vectoriel, tel que GCC le compile pour `isa`."""
    src = open(f"{folder}/{path}", encoding="utf-8").read()
    body = src[src.index("\n#else") : src.rindex("#endif")]
    name = re.search(r"static void (\w+)\(", body).group(1)
    n = int(re.search(r"_(\d+)$", name).group(1))
    consts = re.findall(r"DVK\((KP\w+), \+([0-9.]+)\);", body)
    inner = loop_body(body)
    inner = re.sub(r"LD\(&\(xi\[0\]\), ivs, &\(xi\[[^]]*\]\)\)", "x[0]", inner)
    inner = re.sub(r"LD\(&\(xi\[WS\(is, (\d+)\)\]\), ivs, &\(xi\[[^]]*\]\)\)", r"x[\1]", inner)
    stores = re.compile(r"ST\(&\(xo\[(0|WS\(os, (\d+)\))\]\), ")
    out = []
    for stmt in re.split(r"(?<=[;{}])", inner):
        stmt = stmt.strip()
        if not stmt:
            continue
        if stmt.startswith("V "):
            names = [v.strip() for v in stmt[2:-1].split(",")]
            out.append(" ".join(f"let {v}: Complex<V>;" for v in names))
            continue
        if stmt in ("{", "}"):
            out.append(stmt)
            continue
        m = stores.match(stmt)
        if m:
            # ST(&(xo[k]), valeur, ovs, &(xo[...])) ; : la valeur est le
            # premier argument après l'adresse.
            args, _ = split_args(stmt, stmt.index("("))
            stmt = f"y[{m.group(2) or 0}] = {args[1]};"
        stmt = re.sub(r"\b(VADD|VSUB|VMUL|VBYI|LDK)\(", lambda m: SIMD_OPS[m.group(1)] + "(", stmt)
        suffix = "" if isa == "avx2" else "_unfused"
        stmt = re.sub(r"\b(VFMA|VFNMS|VFMS)\(", lambda m: FUSED[m.group(1)] + suffix + "(", stmt)
        out.append(stmt)
    if isa == "avx2":
        out, dead = contract(out)
        out = [re.sub(r"\b(vfma|vfnms|vfms)\(", r"\1::<F, V>(", st) for st in out]
        kept = []
        for st in out:
            if st.startswith("let "):
                names = []
                for v in re.findall(r"let (\w+): Complex<V>;", st):
                    names += [f"{v}_a", f"{v}_b"] if v in dead else [v]
                st = " ".join(f"let {v}: Complex<V>;" for v in names)
            kept.append(st)
        out = kept
    left = [s for s in out if re.search(r"\b(LD|ST|xi|xo|WS|V[A-Z]+)\b", s)]
    if left:
        raise ValueError(f"{name} : accès ou opérations non traduits : {left[:3]}")
    generic = "<F: Fma, V: Lanes>" if isa == "avx2" else "<V: Lanes>"
    how = "les produits fusionnés aux sommes" if isa == "avx2" else "sans fusion"
    lines = [
        f"/// {path}, en {isa.upper()} : {how}.",
        "#[inline(always)]",
        f"pub(super) fn {name}_{isa}{generic}(x: &[Complex<V>; {n}], y: &mut [Complex<V>; {n}]) {{",
    ]
    for c, v in consts:
        lines.append(f"    let {c} = V::all({v}_f64 as f32);")
    ind = 1
    for s in out:
        if s == "}":
            ind -= 1
        lines.append("    " * ind + s)
        if s == "{":
            ind += 1
    lines.append("}")
    return "\n".join(lines) + "\n"


def main():
    folder, out = sys.argv[1], sys.argv[2]
    codelets = [convert(folder, path) for path in SCALAR]
    codelets += [convert_simd(folder, path, "avx2") for path in AVX2]
    codelets += [convert_simd(folder, path, "avx") for path in AVX]
    open(out, "w", encoding="utf-8", newline="\n").write("\n".join([HEADER, *codelets]))
    print(f"{len(codelets)} codelets -> {out}")


main()
