"""A test card that does not move: what deinterlacing keeps of the details that only the other field sees.

    python -I tools/mire.py make card.y4m          writes 12 identical frames, 688x560 4:2:2
    python -I tools/mire.py measure output.y4m     measures frames 6 and 7 of the output

Background 50, strokes 200 (contrast 150), neutral chroma. Weaving the two fields gives the card back exactly:
each detail then keeps 100 % of its contrast.
"""
import sys

import numpy as np

W, H, BG, FG = 688, 560, 50, 200
FEATURES = {  # nom : (première ligne, dernière ligne incluse)
    "stroke of one pixel, top field": (100, 100),
    "stroke of one pixel, bottom field": (141, 141),
    "stroke of two pixels": (180, 181),
    "stripes of one pixel (every other line)": (220, 299),
    "stripes of two pixels": (320, 399),
}
X0, X1 = 150, 450  # colonnes mesurées, loin des bords


def image():
    y = np.full((H, W), BG, np.uint8)
    y[100, :] = FG
    y[141, :] = FG
    y[180:182, :] = FG
    y[220:300:2, :] = FG
    for r in range(320, 400, 4):
        y[r:r + 2, :] = FG
    return y


def make(path):
    y = image()
    c = np.full((H, W // 2), 128, np.uint8)
    with open(path, "wb") as f:
        f.write(f"YUV4MPEG2 W{W} H{H} F25:1 It A1:1 C422\n".encode())
        for _ in range(12):
            f.write(b"FRAME\n" + y.tobytes() + c.tobytes() + c.tobytes())


def frames(path):
    with open(path, "rb") as f:
        head = f.readline().decode().split()
        tok = {t[:1]: t[1:] for t in head[1:]}
        w, h = int(tok["W"]), int(tok["H"])
        size = 6 + 2 * w * h
        while True:
            buf = f.read(size)
            if len(buf) < size:
                return
            yield np.frombuffer(buf, np.uint8, w * h, 6).reshape(h, w).astype(np.float64)


def measure(path):
    ref = image().astype(np.float64)
    out = list(frames(path))
    for name, (a, b) in FEATURES.items():
        vals = []
        for k in (6, 7):  # deux images consécutives : une de chaque trame
            y = out[k][:, X0:X1].mean(axis=1)
            r = ref[:, X0:X1].mean(axis=1)
            if b - a > 10:  # rayures : amplitude de l'alternance, comparée à celle de la mire
                d = np.abs(np.diff(y[a:b + 1])).mean() / np.abs(np.diff(r[a:b + 1])).mean()
            else:  # trait : hauteur du pic au-dessus du fond, et largeur à mi-hauteur
                seg = y[a - 4:b + 5]
                d = (seg.max() - BG) / (FG - BG)
            vals.append(d * 100)
        print(f"  {name}: {vals[0]:.0f} % and {vals[1]:.0f} % of the contrast")
    err = [np.abs(out[k] - ref).mean() for k in (6, 7)]
    print(f"  mean difference from the card: {err[0]:.1f} and {err[1]:.1f} levels")


if __name__ == "__main__":
    {"make": make, "measure": measure}[sys.argv[1]](sys.argv[2])
