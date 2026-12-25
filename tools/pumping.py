"""Pompage de netteté entre deux sorties de qtgmc, en luma.

Usage : python -I tools/pumping.py A.y4m B.y4m [--declared FICHIER.npy]

Pour chaque image, l'estimateur d'Immerkær (1996) mesure l'énergie de haute
fréquence : sqrt(π/2)/(6(W-2)(H-2)) · Σ|I * N|, N le noyau laplacien
[[1,-2,1],[-2,4,-2],[1,-2,1]], qui annule surfaces planes et rampes. Bruit,
texture et renforcement de netteté y contribuent. Une sortie régulière garde
cette énergie à peu près constante d'une image à l'autre ; une sortie qui
alterne images renforcées et images molles la fait sauter. Le script donne le
saut moyen |s[n] - s[n-1]| rapporté à la moyenne, en %, sur toute la durée et
par tranches de 2 s, et l'énergie moyenne des images que --declared (sortie
--save de scd_sweep.py) marque comme déclarées changement de scène.
"""
import argparse

import numpy as np


def frames(path):
    with open(path, "rb") as f:
        head = f.readline()
    tok = dict((t[:1], t[1:]) for t in head.split()[1:])
    w, h = int(tok[b"W"]), int(tok[b"H"])
    chroma = {b"422": w * h, b"444": 2 * w * h, b"mon": 0}.get(tok.get(b"C", b"420")[:3], w * h // 2)
    size = w * h + chroma
    data = np.memmap(path, dtype=np.uint8, mode="r", offset=len(head))
    n = len(data) // (6 + size)
    return data[: n * (6 + size)].reshape(n, 6 + size)[:, 6 : 6 + w * h].reshape(n, h, w)


def energy(img):
    x = img.astype(np.int32)
    lap = (x[:-2, :-2] - 2 * x[:-2, 1:-1] + x[:-2, 2:]
           - 2 * x[1:-1, :-2] + 4 * x[1:-1, 1:-1] - 2 * x[1:-1, 2:]
           + x[2:, :-2] - 2 * x[2:, 1:-1] + x[2:, 2:])
    h, w = img.shape
    return np.sqrt(np.pi / 2) * np.abs(lap).sum() / (6 * (w - 2) * (h - 2))


def jump(s):
    return 100 * np.abs(np.diff(s)).mean() / s.mean()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("a")
    ap.add_argument("b")
    ap.add_argument("--declared")
    a = ap.parse_args()
    fa, fb = frames(a.a), frames(a.b)
    n = min(len(fa), len(fb))
    sa = np.array([energy(fa[i]) for i in range(n)])
    sb = np.array([energy(fb[i]) for i in range(n)])
    declared = np.load(a.declared)[:n] if a.declared else np.zeros(n, bool)
    print(f"{n} images ; saut moyen d'une image à l'autre : A {jump(sa):.1f} %, B {jump(sb):.1f} %")
    if declared.any():
        for name, m in (("déclarées", declared), ("autres", ~declared)):
            print(f"   énergie moyenne, images {name} ({m.sum()}) : A {sa[m].mean():.3f}, B {sb[m].mean():.3f}")
    for s0 in range(0, n, 100):
        sl = slice(s0, s0 + 100)
        print(f"   {s0 / 50:5.1f}-{(s0 + 100) / 50:5.1f} s : A {jump(sa[sl]):5.1f} %, B {jump(sb[sl]):5.1f} % "
              f"({int(declared[sl].sum())} déclarées)")


main()
