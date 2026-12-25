"""Détection de changement de scène de MVTools, mesurée sur un export de vecteurs.

Usage : python -I tools/scd_sweep.py VECTEURS XR YR [--bs 16] [--thscd2 98] [--luma] [--save FICHIER.npy]

VECTEURS est la sortie de `qtgmc ENTRÉE SORTIE.vec TFF=... --stage vectors` :
pour chaque image du bob, bVec1, fVec1, bVec2 et fVec2 au format de MVTools
(longueur, taille, validité, puis les niveaux du plus grossier au plus fin,
chacun en blocs x i32, y i32, sad i64). XR et YR sont les facteurs de
sous-échantillonnage de la chroma (2 1 pour du 4:2:2), --bs la taille de bloc
(16 dans Slower). Les seuils suivent fgopIsUsable et scaleThSCD de MVTools,
chroma comprise (ChromaMotion, vrai dans les préréglages courants) ; --luma
pour des vecteurs cherchés sur la seule luminance (ChromaMotion=False), où
MVTools n'ajoute pas au seuil la part de la chroma.

Le fichier est lu champ par champ : un export de plusieurs gigaoctets n'occupe
que quelques mégaoctets de mémoire.

Pour chaque ThSCD1 du balayage, le script compte les champs déclarés
changement de scène, en séparant ceux qui tombent à moins de trois trames
d'un « événement », c'est-à-dire d'une image que bVec1 déclare encore avec
ThSCD1=400. Ces événements sont à confronter à une détection indépendante,
par exemple le filtre scdet de ffmpeg sur la même plage.
"""
import argparse
import struct

import numpy as np

NAMES = ["bVec1", "fVec1", "bVec2", "fVec2"]
SWEEP = (180, 200, 220, 250, 300, 350, 400, 500)
BLOCK = np.dtype([("x", "<i4"), ("y", "<i4"), ("sad", "<i8")])


def fields(path):
    """Les champs de l'export, image par image : (validité, SAD du niveau fin)."""
    with open(path, "rb") as f:
        while True:
            frame = []
            for _ in NAMES:
                head = f.read(4)
                if not head:
                    return
                (length,) = struct.unpack("<i", head)
                body = f.read(length)
                total, valid = struct.unpack_from("<ii", body, 0)
                q, last = 8, None
                while q < total:
                    (size,) = struct.unpack_from("<i", body, q)
                    last = np.frombuffer(body, dtype=BLOCK, count=(size - 4) // 16, offset=q + 4)["sad"]
                    q += size
                frame.append((bool(valid), last))
            yield frame


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("vectors")
    ap.add_argument("xr", type=int)
    ap.add_argument("yr", type=int)
    ap.add_argument("--bs", type=int, default=16)
    ap.add_argument("--thscd2", type=int, default=98)
    ap.add_argument("--luma", action="store_true", help="vecteurs cherchés sans la chroma (ChromaMotion=False)")
    ap.add_argument("--save", help="FICHIER.npy : par image, bVec1 déclaré changement de scène avec ThSCD1=180")
    a = ap.parse_args()

    def th1_of(t):
        v = t * a.bs * a.bs // 64
        return v if a.luma else v + v // (a.xr * a.yr) * 2

    th1 = np.array([th1_of(t) for t in SWEEP])
    px = a.bs * a.bs + (0 if a.luma else 2 * (a.bs // a.xr) * (a.bs // a.yr))
    # flags[k] : par image, un booléen par seuil du balayage.
    flags = [[] for _ in NAMES]
    hist = np.zeros(400, np.int64)
    nb = th2 = None
    for frame in fields(a.vectors):
        for k, (valid, sad) in enumerate(frame):
            if nb is None:
                nb = len(sad)
                th2 = a.thscd2 * nb // 256
            if not valid:
                flags[k].append(np.zeros(len(SWEEP), bool))
                continue
            over = (sad[:, None] > th1[None, :]).sum(axis=0)
            flags[k].append(over > th2)
            if k == 0:
                hist += np.bincount(np.minimum(sad * 10 // px, 399), minlength=400)
    flags = [np.array(f) for f in flags]
    n = len(flags[0])
    print(f"{n} images du bob, {nb} blocs par champ ; ThSCD2={a.thscd2} : plus de {th2} blocs")
    cum = np.cumsum(hist) / hist.sum()
    med, p90 = np.searchsorted(cum, 0.5) / 10, np.searchsorted(cum, 0.9) / 10
    print(f"bVec1 : SAD par pixel ({'luma' if a.luma else 'luma et chroma'}), médiane {med:.1f}, "
          f"90e centile {p90:.1f} ; "
          f"seuil de ThSCD1=180 : {th1_of(180) / px:.2f} par pixel")
    i400 = SWEEP.index(400)
    events = list(np.nonzero(flags[0][:, i400])[0])
    near = np.zeros(n, bool)
    for e in events:
        near[max(0, e - 3) : e + 4] = True
    print(f"événements (bVec1 à ThSCD1=400) aux images : {events}")
    print("ThSCD1 : champs déclarés hors événements / près des événements, pour " + ", ".join(NAMES))
    for j, t in enumerate(SWEEP):
        cells = [f"{int((f[:, j] & ~near).sum()):5d} /{int((f[:, j] & near).sum()):3d}" for f in flags]
        print(f"   {t:4d} : " + "  ".join(cells))
    if a.save:
        np.save(a.save, flags[0][:, SWEEP.index(180)])


main()
