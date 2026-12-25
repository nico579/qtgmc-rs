"""Test scenes whose answer is known.

A progressive scene at 50 frames a second is interlaced as a camera would do it (top field first, noise of its
own in each field): the output of a deinterlacer can then be compared, frame by frame, with the original scene.

    python -I tools/scene.py make SCENE interlaced.y4m truth.y4m [--noise 2] [--fields 60]
    python -I tools/scene.py score output.y4m truth.y4m [--skip 4] [--border 16] [--worst] [--scene SCENE] [--blur 0.7]
    python -I tools/scene.py refield capture.y4m interlaced.y4m truth.y4m [--parity 0]

`refield` makes the same pair from a real interlaced video: its top fields, each one a progressive picture of
half height, become the truth, which is then interlaced again two by two.

Scenes (speeds in pixels per field):
    static    nothing moves
    pan       horizontal pan, 1.75
    tilt05    vertical pan, 0.5 line
    tilt1     vertical pan, 1 line: the critical speed, at which two neighbouring fields see the same lines of
              the scene
    diag      slanting, 1.25 and 0.25
    zoom      zoom in by 0.4 % per field: every vertical speed from 0 in the centre to 1.15 line at the top and
              at the bottom
    objects   a panning background and four objects crossing one another, one of them 12x12 pixels: occlusions
              and small objects
    shake     a hand-held camera: a drift of 1 and 0.25 and a tremor, of 3 pixels over 12 fields across and of
              one line over 10 fields up and down. The speed changes at every field: the motion towards the
              neighbouring field departs from half the motion towards the field of the same parity, by up to 0.4
              pixel across and 0.18 line up and down, which no constant speed does
    jitter    the slant of diag, each field of which slides as one block, as under the floating time base of a
              video recorder: a shift drawn for each field, Gaussian, with a standard deviation of 0.35 pixel
              across. Between the two fields of a frame the gap has a standard deviation of 0.5 pixel, the one
              measured on the left edge of a VHS capture

The texture is that of "dead leaves" (Matheron, 1968): discs whose radii follow a power law, laid one on top of
another, the target of the ISO 19567-2 standard, which measures the texture lost by cameras. Its sharp outlines
cover every scale, down to the pixel. The rendering is done to a quarter of a pixel, then reduced by the
three-lobed Lanczos filter of common resizers (swscale, Pillow). Like the optical filter of a camera, it cuts
the details finer than the grid instead of folding them: a scene that slides by a fraction of a pixel can then
be found again from one frame to the next by interpolation, which a plain average of 4x4 squares did not allow.
Displacements that are multiples of a quarter of a pixel remain exact.

`score` also judges steadiness, by the variation of the error in time: what changes in the output without
changing in the truth, the shimmer that the eye sees. "Per pixel", it compares the errors of two neighbouring
frames at the same place. That is only fair on a scene that does not move: elsewhere, an error that follows the
content, a blur for instance, passes for unsteady.

"Along the motion", with --scene, it follows each point of the scene. A deinterlacer shimmers because the same
point falls now on a line that was transmitted, now on a line that was rebuilt: so the measure compares the
error at a point with that of the first earlier frame where this point was a whole number of lines away, and on
a line of the other kind. On tilt05, that is two frames back (one line higher); on diag, four. The vertical
comparison is then exact; only a fractional horizontal shift is read by interpolation (Lanczos, 8 lobes). At the
critical speed of tilt1, a point always stays on the same kind of line: the comparison is made with the previous
frame. The edges of objects and the uncovered areas are left out. The zoom does not have this measure, since
each of its lines has its own speed, nor does the hand-held camera, whose speed changes at every field, nor the
sliding fields.

With --blur, it adds a judge at equal blur: the difference between the output and the truth, smoothed by a
Gaussian of this standard deviation (0.7 pixel is suitable), then counted over all the lines. Noise, independent
from one pixel to the next, melts there, and a badly placed edge stays: an output that averages the noise of the
fields gains almost nothing any more by that smoothing alone.
"""
import argparse
import math
import sys

import numpy as np

S = 4  # suréchantillonnage du rendu
A = 3  # lobes du filtre de Lanczos qui réduit le rendu
AW = 8  # lobes de l'interpolation horizontale de la mesure de stabilité
W, H = 720, 576
M = 128  # marge de la texture de fond, en pixels, pour les déplacements

SCENES = {
    "static": {"v": (0.0, 0.0)},
    "pan": {"v": (1.75, 0.0)},
    "tilt05": {"v": (0.0, 0.5)},
    "tilt1": {"v": (0.0, 1.0)},
    "diag": {"v": (1.25, 0.25)},
    "zoom": {"zoom": 1.004},
    "objects": {
        "v": (-0.75, 0.0),
        # (forme, largeur, hauteur, x0, y0, vx, vy) en pixels et pixels par trame
        "objects": [
            ("rect", 160, 120, 80, 90, 2.5, 0.75),
            ("disc", 100, 100, 520, 330, -1.5, -1.25),
            ("rect", 24, 300, 260, 140, 3.0, 0.0),
            ("rect", 12, 12, 610, 440, -2.0, 0.5),
        ],
    },
    # Par axe : dérive (pixels par trame), amplitude (pixels) et période
    # (trames) du tremblement.
    "shake": {"drift": (1.0, 0.25), "amp": (3.0, 1.0), "period": (12, 10)},
    # L'oblique de diag, dont chaque trame glisse en bloc : par axe,
    # l'écart-type (pixels) du décalage tiré pour chaque trame.
    "jitter": {"v": (1.25, 0.25), "jitter": (0.35, 0.0)},
}


def offset(spec, t):
    """Déplacement du fond à l'image t, en pixels : v·t pour une translation,
    la dérive et le tremblement pour la caméra à la main, plus le glissement
    propre à la trame t quand la scène en a un."""
    if "drift" in spec:
        return tuple(d * t + a * math.sin(2 * math.pi * t / n) for d, a, n in zip(spec["drift"], spec["amp"], spec["period"]))
    vx, vy = spec["v"]
    jx, jy = field_shift(spec, t)
    return vx * t + jx, vy * t + jy


def field_shift(spec, t):
    """Glissement propre à la trame t, comme sous la base de temps flottante
    d'un magnétoscope : un tirage gaussien dont la graine ne dépend que de t,
    le même à chaque rendu. Nul pour les scènes qui n'en ont pas."""
    if "jitter" not in spec:
        return 0.0, 0.0
    rng = np.random.default_rng(1000 + t)
    sx, sy = spec["jitter"]
    return rng.normal(0, sx), rng.normal(0, sy)


def leaves(w, h, seed):
    """Feuilles mortes de w x h pixels suréchantillonnés, en (Y, U, V) uint8."""
    rng = np.random.default_rng(seed)
    rmin, rmax = 1.0 * S, 100.0 * S
    a, b = rmin**-2, rmax**-2
    # Aire moyenne d'un disque de densité r^-3 : 2·pi·rmin²·ln(rmax/rmin) ;
    # cinq couches en moyenne couvrent le plan.
    n = int(5 * w * h / (2 * np.pi * rmin**2 * np.log(rmax / rmin)))
    r = (a - rng.random(n) * (a - b)) ** -0.5
    cx, cy = rng.random(n) * w, rng.random(n) * h
    col = np.stack([rng.uniform(30, 220, n), rng.uniform(80, 176, n), rng.uniform(80, 176, n)], 1).round().astype(np.uint8)
    img = np.full((h, w, 3), 128, np.uint8)
    for i in range(n):
        x0, x1 = max(0, int(cx[i] - r[i])), min(w, int(cx[i] + r[i]) + 1)
        y0, y1 = max(0, int(cy[i] - r[i])), min(h, int(cy[i] + r[i]) + 1)
        if x0 >= x1 or y0 >= y1:
            continue
        yy, xx = np.ogrid[y0:y1, x0:x1]
        m = (xx + 0.5 - cx[i]) ** 2 + (yy + 0.5 - cy[i]) ** 2 <= r[i] ** 2
        img[y0:y1, x0:x1][m] = col[i]
    return img


def lanczos(x, a):
    """Noyau de Lanczos à a lobes : un sinus cardinal, fenêtré par un sinus
    cardinal a fois plus large."""
    return np.where(np.abs(x) < a, np.sinc(x) * np.sinc(x / a), 0.0)


def reduce(img4):
    """Du suréchantillonné à la taille finale, axe par axe : chaque pixel pèse
    les sous-pixels voisins par le noyau de Lanczos (A lobes) centré sur lui ;
    au bord, l'image se prolonge par ses derniers sous-pixels."""
    k = np.arange(2 * A * S)
    w = lanczos((k - A * S + 0.5) / S, A)
    w /= w.sum()
    out = img4.astype(np.float32)
    for axis in (0, 1):
        p = np.moveaxis(out, axis, 0)
        n = p.shape[0] // S
        p = np.concatenate([np.repeat(p[:1], A * S, 0), p, np.repeat(p[-1:], A * S, 0)])
        acc = np.zeros((n,) + p.shape[1:], np.float32)
        # Le centre du pixel i tombe entre les sous-pixels S·i + S/2 - 1 et S·i + S/2.
        for j in k:
            acc += w[j] * p[j + S // 2 : j + S // 2 + n * S : S]
        out = np.moveaxis(acc, 0, axis)
    return out


def render(scene, fields):
    """Les images progressives de la scène, en float (Y, U, V pleine résolution)."""
    spec = SCENES[scene]
    bg = leaves((W + 2 * M) * S, (H + 2 * M) * S, 1)
    fg = leaves(400 * S, 400 * S, 2) if "objects" in spec else None
    out = []
    for t in range(fields):
        if "zoom" in spec:
            z = spec["zoom"] ** t
            iy = np.round(M * S + H * S / 2 + (np.arange(H * S) + 0.5 - H * S / 2) / z - 0.5).astype(int)
            ix = np.round(M * S + W * S / 2 + (np.arange(W * S) + 0.5 - W * S / 2) / z - 0.5).astype(int)
            f4 = bg[np.ix_(iy, ix)]
        else:
            ox, oy = offset(spec, t)
            # La scène avance : la fenêtre recule d'autant dans la texture.
            x0 = M * S - round(ox * S)
            y0 = M * S - round(oy * S)
            if not (0 <= x0 <= 2 * M * S and 0 <= y0 <= 2 * M * S):
                sys.exit(f"{scene}: at field {t}, the scene leaves the texture, whose margin is {M} pixels; use fewer --fields")
            f4 = bg[y0 : y0 + H * S, x0 : x0 + W * S].copy()
        for k, (shape, ow, oh, ox, oy, vx, vy) in enumerate(spec.get("objects", [])):
            x = round((ox + vx * t) * S)
            y = round((oy + vy * t) * S)
            w4, h4 = ow * S, oh * S
            tex = fg[(k * 90) % (400 * S - h4) :][:h4, (k * 70) % (400 * S - w4) :][:, :w4]
            if shape == "disc":
                yy, xx = np.ogrid[0:h4, 0:w4]
                mask = (xx + 0.5 - w4 / 2) ** 2 / (w4 / 2) ** 2 + (yy + 0.5 - h4 / 2) ** 2 / (h4 / 2) ** 2 <= 1
            else:
                mask = np.ones((h4, w4), bool)
            # Partie visible dans l'image.
            ax0, ay0 = max(0, x), max(0, y)
            ax1, ay1 = min(W * S, x + w4), min(H * S, y + h4)
            if ax0 >= ax1 or ay0 >= ay1:
                continue
            sub = (slice(ay0 - y, ay1 - y), slice(ax0 - x, ax1 - x))
            dst = f4[ay0:ay1, ax0:ax1]
            dst[mask[sub]] = tex[sub][mask[sub]]
        out.append(reduce(f4))
    return out


def y4m_header(w, h, fps, interlace):
    return f"YUV4MPEG2 W{w} H{h} F{fps} I{interlace} A1:1 C422\n".encode()


def planes422(img):
    """(H, W, 3) float -> Y, U, V en 4:2:2 (chroma moyennée par paires)."""
    y = img[:, :, 0]
    u = img[:, :, 1].reshape(H, W // 2, 2).mean(2)
    v = img[:, :, 2].reshape(H, W // 2, 2).mean(2)
    return [y, u, v]


def to8(p):
    return np.clip(np.round(p), 0, 255).astype(np.uint8)


def make(a):
    frames = render(a.scene, a.fields)
    rng = np.random.default_rng(3)
    with open(a.truth, "wb") as f:
        f.write(y4m_header(W, H, "50:1", "p"))
        for img in frames:
            f.write(b"FRAME\n")
            for p in planes422(img):
                f.write(to8(p).tobytes())
    with open(a.interlaced, "wb") as f:
        f.write(y4m_header(W, H, "25:1", "t"))
        for i in range(0, a.fields - 1, 2):
            f.write(b"FRAME\n")
            top, bottom = planes422(frames[i]), planes422(frames[i + 1])
            for pt, pb in zip(top, bottom):
                p = pt.copy()
                p[1::2] = pb[1::2]
                f.write(to8(p + rng.normal(0, a.noise, p.shape)).tobytes())
    print(f"{a.scene}: {a.fields // 2} interlaced frames, noise {a.noise}")


def refield(a):
    """Les trames d'une parité d'une vidéo entrelacée 4:2:2, prises pour des
    images progressives de demi-hauteur, puis entrelacées à nouveau : une
    vérité tirée d'une vraie source, avec son bruit, sa texture et son
    mouvement. Une seule parité, pour que les images ne sautent pas d'une
    demi-ligne de l'une à l'autre."""
    frames = read_y4m(a.source)
    h, w = frames[0][0].shape
    if frames[0][1].shape != (2, h, w // 2):
        sys.exit("refield: the source must be 4:2:2 (ffmpeg ... -pix_fmt yuv422p)")
    with open(a.source, "rb") as f:
        tags = {t[:1]: t[1:] for t in f.readline().split()[1:]}
    num, den = (int(x) for x in tags[b"F"].decode().split(":"))
    fields = [(y[a.parity :: 2], c[:, a.parity :: 2]) for y, c in frames]
    fields = fields[: len(fields) // 2 * 2]
    hf = fields[0][0].shape[0] // 2 * 2
    with open(a.truth, "wb") as f:
        f.write(y4m_header(w, hf, f"{num}:{den}", "p"))
        for y, c in fields:
            f.write(b"FRAME\n" + y[:hf].tobytes() + c[:, :hf].tobytes())
    with open(a.interlaced, "wb") as f:
        f.write(y4m_header(w, hf, f"{num}:{den * 2}", "t"))
        for (y0, c0), (y1, c1) in zip(fields[0::2], fields[1::2]):
            y, c = y0[:hf].copy(), c0[:, :hf].copy()
            y[1::2], c[:, 1::2] = y1[1:hf:2], c1[:, 1:hf:2]
            f.write(b"FRAME\n" + y.tobytes() + c.tobytes())
    print(f"{len(fields)} fields of {w}x{hf}, {len(fields) // 2} interlaced frames")


def read_y4m(path):
    data = open(path, "rb").read()
    end = data.index(b"\n")
    tags = {t[:1]: t[1:] for t in data[:end].split()[1:]}
    w, h = int(tags[b"W"]), int(tags[b"H"])
    c = tags.get(b"C", b"420").decode()
    cw, ch = {"420": (w // 2, h // 2), "422": (w // 2, h), "444": (w, h)}[c[:3]]
    size = w * h + 2 * cw * ch
    frames, pos = [], end + 1
    while pos < len(data):
        pos = data.index(b"\n", pos) + 1
        buf = np.frombuffer(data, np.uint8, size, pos)
        frames.append((buf[: w * h].reshape(h, w), buf[w * h :].reshape(2, ch, cw)))
        pos += size
    return frames


def occupants(scene, t):
    """Ce que montre chaque pixel de l'image t, jugé en son centre : 0 pour le
    fond, k + 1 pour l'objet k (le dernier dessiné recouvre les autres)."""
    lab = np.zeros((H, W), np.int16)
    yy, xx = np.mgrid[0:H, 0:W] + 0.5
    for k, (shape, ow, oh, ox, oy, vx, vy) in enumerate(SCENES[scene].get("objects", [])):
        x, y = ox + vx * t, oy + vy * t
        if shape == "disc":
            m = ((xx - x - ow / 2) / (ow / 2)) ** 2 + ((yy - y - oh / 2) / (oh / 2)) ** 2 <= 1
        else:
            m = (xx >= x) & (xx < x + ow) & (yy >= y) & (yy < y + oh)
        lab[m] = k + 1
    return lab


def near_edges(lab, r):
    """Pixels à au plus r pixels, en ligne comme en colonne, d'un changement
    d'occupant : le filtre du rendu, ou l'interpolation, y mêle deux
    mouvements."""
    edge = np.zeros(lab.shape, bool)
    edge[1:] |= lab[1:] != lab[:-1]
    edge[:-1] |= lab[1:] != lab[:-1]
    edge[:, 1:] |= lab[:, 1:] != lab[:, :-1]
    edge[:, :-1] |= lab[:, 1:] != lab[:, :-1]
    for _ in range(2):  # les lignes, puis les colonnes (par la transposée)
        grown = edge.copy()
        for s in range(1, r + 1):
            grown[s:] |= edge[:-s]
            grown[:-s] |= edge[s:]
        edge = grown.T
    return edge


def lag(vy):
    """Écart d'images de la mesure le long du mouvement, pour une vitesse
    verticale vy : le premier où le même point de la scène est à un nombre
    entier de lignes, et sur une ligne de l'autre parité. À la vitesse critique
    d'une ligne par trame, aucun ne change la parité : le premier entier."""
    whole = [n for n in range(1, 9) if n * vy == round(n * vy)]
    flips = [n for n in whole if (round(n * vy) + n) % 2]
    return (flips or whole)[0]


def tracks(scene):
    """Les mouvements d'une scène de translation, le fond puis chaque objet :
    écart d'images n, décalage vertical entier dy, colonnes lues dans l'image
    d'avant (q), matrice qui y lit une ligne (simple décalage si le décalage
    horizontal est entier, Lanczos à AW lobes sinon), colonnes où cette
    lecture reste dans l'image, et rayon d'exclusion autour des bords d'objets
    à la source."""
    spec = SCENES[scene]
    out = []
    for vx, vy in [spec["v"]] + [o[5:7] for o in spec.get("objects", [])]:
        n = lag(vy)
        dx, dy = n * vx, round(n * vy)
        q = np.arange(W) - dx
        if dx == round(dx):
            rx = np.eye(W, k=-round(dx))
            inside, r = (q >= 0) & (q < W), A + 1
        else:
            base = np.floor(q).astype(int)
            rx = np.zeros((W, W))
            for o in range(-AW + 1, AW + 1):
                j = base + o
                ok = (j >= 0) & (j < W)
                rx[np.arange(W)[ok], j[ok]] = lanczos(q - j, AW)[ok]
            rx /= rx.sum(1, keepdims=True)
            inside, r = (base - AW + 1 >= 0) & (base + AW < W), A + 1 + AW
        out.append((n, dy, q, rx, inside, r))
    return out


def along(scene, paths, errors, i, b):
    """Écarts entre l'erreur de l'image i et celle du même point de la scène,
    dans l'image que choisit lag() pour chaque mouvement de paths (tracks) ;
    errors associe aux numéros d'image leur erreur entière (sortie moins
    vérité)."""
    lab, cache = occupants(scene, i), {}
    here = near_edges(lab, A + 1)
    diffs = []
    for k, (n, dy, q, rx, inside, r) in enumerate(paths):
        if i - n not in errors:
            continue
        if (i - n, r) not in cache:
            old = occupants(scene, i - n)
            cache[(i - n, r)] = (old, near_edges(old, r))
        old, there = cache[(i - n, r)]
        rows = np.arange(H) - dy
        okr = (rows >= 0) & (rows < H)
        rows = np.clip(rows, 0, H - 1)
        cols = np.clip(np.round(q).astype(int), 0, W - 1)
        moved = errors[i - n][rows] @ rx.T
        valid = (lab == k) & ~here & (old[rows][:, cols] == k) & ~there[rows][:, cols]
        valid &= okr[:, None] & inside[None, :]
        valid[:b] = valid[H - b :] = False
        valid[:, :b] = valid[:, W - b :] = False
        diffs.append((errors[i] - moved)[valid])
    return np.concatenate(diffs) if diffs else np.empty(0)


def psnr(mse):
    return 10 * np.log10(255**2 / mse) if mse > 0 else float("inf")


def gauss_blur(a, sigma):
    """a lissé par une gaussienne séparable d'écart-type sigma, tronquée à
    quatre écarts-types, les bords répétés."""
    r = int(np.ceil(4 * sigma))
    k = np.exp(-np.arange(-r, r + 1) ** 2 / (2 * sigma * sigma))
    k /= k.sum()
    p = np.pad(a, r, mode="edge")
    h = sum(k[j] * p[:, j : j + a.shape[1]] for j in range(2 * r + 1))
    return sum(k[j] * h[j : j + a.shape[0]] for j in range(2 * r + 1))


def score(a):
    out, ref = read_y4m(a.output), read_y4m(a.truth)
    n = min(len(out), len(ref))
    b = a.border
    rows, cols = ref[0][0].shape
    inner = np.s_[b : rows - b, b : cols - b]
    inner_chroma = np.s_[:, b : rows - b, b // 2 : (cols - b) // 2]
    se = {"trans": [], "miss": [], "chroma": [], "temp": []}
    blurred = []
    if a.scene and ref[0][0].shape != (H, W):
        sys.exit(f"score: --scene expects frames of {W}x{H}, those of make")
    paths = tracks(a.scene) if a.scene else None
    errors = {}  # erreurs entières des huit dernières images, pour la mesure le long du mouvement
    moving = []  # sa somme des carrés et son nombre de pixels, image par image
    worst = []
    prev = None
    for i in range(a.skip, n - a.skip):
        full = out[i][0].astype(np.float64) - ref[i][0].astype(np.float64)
        d = full[inner]
        # Lignes transmises : parité i (trame du haut d'abord), décalée du bord.
        p = (i + b) % 2
        se["trans"].append((d[p::2] ** 2).mean())
        se["miss"].append((d[1 - p :: 2] ** 2).mean())
        if a.worst:
            worst.append(np.abs(d[1 - p :: 2]).ravel())
        if a.blur:
            blurred.append((gauss_blur(full, a.blur)[inner] ** 2).mean())
        oc = out[i][1][inner_chroma].astype(np.float64)
        rc = ref[i][1][inner_chroma].astype(np.float64)
        se["chroma"].append(((oc - rc) ** 2).mean())
        if prev is not None:
            se["temp"].append(((full - prev)[inner] ** 2).mean())
        prev = full
        if paths:
            errors[i] = full
            diff = along(a.scene, paths, errors, i, b)
            moving.append(((diff**2).sum(), diff.size))
            for j in [j for j in errors if j <= i - 8]:
                del errors[j]
    m = {k: float(np.mean(v)) for k, v in se.items()}
    total = (m["trans"] + m["miss"]) / 2
    line = (
        f"luma PSNR {psnr(total):.2f} dB (transmitted lines {psnr(m['trans']):.2f}, missing lines {psnr(m['miss']):.2f}), "
        f"chroma {psnr(m['chroma']):.2f}; steadiness {psnr(m['temp']):.2f} per pixel"
    )
    sq, count = map(sum, zip(*moving)) if moving else (0, 0)
    if count:
        line += f", {psnr(sq / count):.2f} along the motion"
    print(line)
    if blurred:
        print(f"at equal blur (standard deviation {a.blur:g}): {psnr(float(np.mean(blurred))):.2f} dB")
    if a.worst:
        e = np.concatenate(worst)
        print(f"missing lines: worst thousandth {np.percentile(e, 99.9):.0f} levels, {100 * (e > 30).mean():.2f} % of errors above 30")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    mk = sub.add_parser("make")
    mk.add_argument("scene", choices=SCENES)
    mk.add_argument("interlaced")
    mk.add_argument("truth")
    mk.add_argument("--noise", type=float, default=2.0, help="standard deviation of the noise of each field (default 2)")
    mk.add_argument("--fields", type=int, default=60)
    sc = sub.add_parser("score")
    sc.add_argument("output")
    sc.add_argument("truth")
    sc.add_argument("--skip", type=int, default=4, help="frames ignored at the beginning and at the end")
    sc.add_argument("--border", type=int, default=16, help="border ignored, in pixels (even; 0 counts everything)")
    sc.add_argument("--worst", action="store_true", help="add the worst errors of the missing lines")
    sc.add_argument("--blur", type=float, default=0, metavar="SIGMA", help="add the judge at equal blur, the difference smoothed by a Gaussian of this deviation")
    sc.add_argument(
        "--scene",
        choices=[s for s in SCENES if "v" in SCENES[s] and "jitter" not in SCENES[s]],
        help="the scene given to make: also measure steadiness along its motion (not for the zoom, where each line has its own "
        "speed, nor the hand-held camera, where it changes at every field, nor the sliding fields)",
    )
    rf = sub.add_parser("refield")
    rf.add_argument("source")
    rf.add_argument("interlaced")
    rf.add_argument("truth")
    rf.add_argument("--parity", type=int, default=0, choices=(0, 1), help="0: top fields (default)")
    a = ap.parse_args()
    {"make": make, "score": score, "refield": refield}[a.cmd](a)


if __name__ == "__main__":
    sys.exit(main())
