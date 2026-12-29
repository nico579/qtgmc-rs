"""Random testing: the QTGMC of havsfunc r33 against the port, on settings and videos drawn at random.

tools/compare_havsfunc.py checks the settings one thought of; this looks for those nobody thought of (the
"differential testing" of William McKeeman, 1998). Each case draws a small synthetic video (size, format,
number of frames, field order, interlaced flag, with or without a cut) and a few of the eighty-nine settings
of QTGMC, sometimes a wrong one, then compares the two outputs byte for byte. When havsfunc refuses a case,
the port must refuse it too, with a message and not a panic. From a case that fails, the tool removes the
settings one by one and keeps only those that matter.

The same seed gives the same cases again. They run in a child process: if a plugin brings Python down, the
draw goes on with the next case.

Left aside (see `out_of_scope`), because VapourSynth stops dead or does not give the same answer twice: grids
of two rows of blocks, ThSCD1=0, Overlap=0 when MCompensate is used and, except with --noise, denoising; above
8 bits, FFT3DFilter after motion compensation too. Two differences are intended, and are not counted as such:
the port accepts a few videos that VapourSynth refuses (SPARED), and from InputType=1 on it takes the input for
progressive, whatever its flag says.

With --noise, the video keeps a fixed size, that of the FFTW plans frozen in tools/fftwf-wisdom.txt, and its
left columns are white; with --cuts, every video changes shot, and the --scene-cuts option of the port is
judged; with --bits, the video has more than 8 bits, and havsfunc is corrected (see tools/compare_havsfunc.py
for all three).

Usage, with the Python of the reference environment:
    python -I tools/fuzz_havsfunc.py HAVSFUNC_DIR target/release/qtgmc.exe WORK_DIR \\
        [--seed=1] [--count=300] [--only=17] [--noise] [--cuts] [--bits=10]
To replay a case, as the tool wrote it:
    ... --video="w=146 h=164 frames=2 format=420jpeg" --settings='TFF=True BlockSize=4'
"""
import argparse
import array
import ctypes
import functools
import os
import random
import shlex
import subprocess
import sys

# ---------------------------------------------------------------------------
# Ce qu'on tire au sort
# ---------------------------------------------------------------------------

PRESETS = ["Placebo", "Very Slow", "Slower", "Slow", "Medium", "Fast", "Faster", "Very Fast", "Super Fast", "Ultra Fast", "Draft"]
REPS = [0, 1, 2, 3, 4, 5, 6, 7, 10, 11, 12, 13, 21, 22, 34, 43, 52, 61, 73]
EDI = ["NNEDI3", "EEDI3", "EEDI3+NNEDI3", "bob"]
BOOL = [True, False]

SETTINGS = {
    "TR0": [0, 1, 2], "TR1": [0, 1, 2], "TR2": [0, 1, 2, 3], "Rep0": REPS, "Rep1": REPS, "Rep2": REPS, "EdiMode": EDI, "RepChroma": BOOL,
    "NNSize": [0, 1, 2, 3, 4, 5, 6], "NNeurons": [0, 1, 2, 3, 4], "EdiQual": [1, 2], "EdiMaxD": [1, 4, 9, 20, 40], "ChromaEdi": ["", "NNEDI3", "bob"],
    "Sharpness": [0.0, 0.2, 0.55, 1.0, 1.5, 2.0], "SMode": [0, 1, 2], "SLMode": [0, 1, 2, 3, 4], "SLRad": [0, 1, 2, 3], "SOvs": [0, 1, 3],
    "SVThin": [0.0, 0.3, 1.0, 2.0], "Sbb": [0, 1, 2, 3], "SrchClipPP": [0, 1, 2, 3], "SubPel": [1, 2, 4], "SubPelInterp": [0, 1, 2],
    "BlockSize": [4, 8, 16, 32, 64], "Overlap": [0, 1, 2, 3, 4, 6, 8, 16, 32], "Search": [0, 1, 2, 3, 4, 5, 6, 7], "SearchParam": [0, 1, 2, 4, 8],
    "PelSearch": [0, 1, 2, 4], "ChromaMotion": BOOL, "TrueMotion": BOOL, "Lambda": [0, 100, 1000, 8000], "LSAD": [0, 400, 1200, 5000],
    "PNew": [0, 25, 50, 200], "PLevel": [0, 1, 2], "GlobalMotion": BOOL, "DCT": [0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
    "ThSAD1": [0, 100, 640, 3000], "ThSAD2": [0, 60, 256, 2000], "ThSCD1": [60, 180, 300, 2000], "ThSCD2": [0, 30, 98, 200, 255],
    "SourceMatch": [0, 1, 2, 3], "MatchPreset": PRESETS[:10], "MatchEdi": EDI, "MatchPreset2": PRESETS[:10], "MatchEdi2": EDI + [""],
    "MatchTR2": [0, 1, 2], "MatchEnhance": [0.0, 0.3, 0.5, 1.0], "Lossless": [0, 1, 2], "InputType": [0, 1, 2, 3],
    "ProgSADMask": [0.0, 2.5, 10.0, 40.0], "FPSDivisor": [1, 2, 3, 5], "ShutterBlur": [0, 1, 2, 3], "ShutterAngleSrc": [0, 90, 180.0],
    "ShutterAngleOut": [90, 180, 270.5, 360], "SBlurLimit": [0, 1, 4, 10], "Border": BOOL, "Precise": BOOL, "Tuning": ["None", "DV-SD", "DV-HD"],
    "ForceTR": [0, 1, 2, 3], "ShowSettings": [False, False, True], "pscrn": [0, 1, 2, 3, 4], "int16_prescreener": BOOL, "int16_predictor": BOOL,
    "exp": [0, 1, 2], "alpha": [0.0, 0.2, 0.7], "beta": [0.0, 0.2], "gamma": [0.0, 20.0, 100.0], "nrad": [0, 1, 2, 3], "vcheck": [0, 1, 2, 3],
}
NOISE = {
    "NoiseProcess": [1, 2], "EZDenoise": [0.5, 2.0], "EZKeepGrain": [0.4, 1.0], "NoisePreset": ["Slower", "Slow", "Medium", "Fast", "Faster"],
    "Denoiser": ["dfttest", "fft3df"], "DenoiseMC": BOOL, "NoiseTR": [0, 1, 2, 3], "Sigma": [0.5, 2.0, 5.0], "ChromaNoise": BOOL,
    "ShowNoise": [False, True, 3.0], "GrainRestore": [0.0, 0.4, 1.0], "NoiseRestore": [0.0, 0.3, 1.0], "NoiseDeint": ["", "bob"],
    "StabilizeNoise": BOOL,
}
# Des valeurs hors de ce que la documentation promet : havsfunc en refuse
# certaines, et s'accommode des autres.
WRONG = {
    "Preset": ["slower", "Fastest"], "TR0": [-1, 3], "TR1": [-1, 3], "TR2": [-1, 4], "Rep0": [-1, 80, 100], "Rep1": [8, 99], "Rep2": [9, 90],
    "EdiMode": ["yadif", ""], "NNSize": [-1, 7], "NNeurons": [-1, 5], "EdiQual": [0, 3], "EdiMaxD": [0, 41], "SMode": [-1, 3],
    "SLMode": [-1, 5], "SLRad": [-1, 4], "SOvs": [-1], "Sbb": [-1, 4], "SrchClipPP": [-1, 4], "SubPel": [0, 3], "SubPelInterp": [-1, 3],
    "BlockSize": [0, 2, 12, 128], "Overlap": [-2, 5, 64], "Search": [-1, 8], "SearchParam": [-1], "PelSearch": [-1], "PNew": [-1, 257], "PLevel": [-1, 3],
    "DCT": [-1, 11], "SourceMatch": [-1, 4], "MatchPreset": ["Draft"], "MatchTR2": [-1, 3], "Lossless": [-1, 3], "InputType": [-1, 4],
    "FPSDivisor": [0, -1], "ShutterBlur": [-1, 4], "ShutterAngleSrc": [400], "ShutterAngleOut": [0, 900], "Tuning": ["VHS"], "ForceTR": [-1, 4],
    "pscrn": [-1, 5], "alpha": [-0.1, 1.5], "beta": [-0.1, 0.9], "gamma": [-1.0], "nrad": [-1, 4], "vcheck": [-1, 4],
    "ThSCD1": [-50, 1, 16320, 16321], "ThSCD2": [-1, 256, 1000], "ThSAD1": [-1, 100000], "ThSAD2": [-1, 100000], "Lambda": [-1, 200000],
    "LSAD": [-1, 100000], "ProgSADMask": [-1.0, 1000.0], "Sharpness": [-1.0, 8.0], "SVThin": [-0.5, 12.0], "MatchEnhance": [-0.5, 3.0],
    "SBlurLimit": [-1, 200], "exp": [-1, 9], "MatchEdi": ["tdeint"], "MatchPreset2": ["Draft"],
}

# Ce que VapourSynth refuse et que le port accepte à dessein : une vidéo d'une
# seule image, SrchClipPP=1 sur une chroma de largeur impaire, et mv.Mask au-delà
# de 8 bits.
SPARED = ("SCDetect: clip must have more than one frame", "Resize error 1027", "Mask: input clip must be GRAY8")

# L'emplacement de la chroma que nomme chaque jeton de y4m, pour _ChromaLocation.
# En 4:2:2 le jeton n'en dit rien, et le port la tient pour centrée.
SITING = {"420jpeg": 1, "420mpeg2": 0, "420paldv": 2, "422": 1}
SITES = ("left", "center", "top_left")
# Ce que NoisePreset choisit : le débruiteur, s'il suit le mouvement, et sur combien d'images voisines.
DENOISERS = {"Slower": ("dfttest", True, 2), "Slow": ("dfttest", True, 1), "Medium": ("dfttest", False, 1),
             "Fast": ("fft3df", False, 1), "Faster": ("fft3df", False, 0)}


def draw(args, n):
    """Le cas de rang n : sa vidéo et ses réglages."""
    r, noise = random.Random(args.seed * 1_000_003 + n), args.noise
    tff = r.random() < 0.6
    if noise:
        w, h, frames = 688, 560, r.choice([5, 6, 7])
    else:
        w = r.choice([64, 72, 96, 100, 128, 146, 180, 2 * r.randrange(24, 100)])
        h = r.choice([48, 64, 72, 100, 128, 164, 4 * r.randrange(10, 50), 2 * r.randrange(20, 100)])
        frames = r.choice([1, 2, 3, 4, 5, 6, 7, 8, 9, 11])
    form = r.choice([*SITING, "444", "mono"])
    if not noise and form in ("444", "mono") and r.random() < 0.3:
        w, h = w - r.randrange(2), h - r.randrange(2)
    video = {"w": w, "h": h, "frames": frames, "format": form, "cut": r.random() < 0.3, "noise": r.choice([0, 2, 6]),
             "flag": r.choice(["fields", "progressive"]), "rate": r.choice(["25:1", "30000:1001"]), "seed": r.randrange(1 << 30), "tff": tff}
    kw = {"TFF": tff}
    if r.random() < 0.85:
        kw["Preset"] = r.choice(PRESETS)
    if noise:
        kw |= {k: r.choice(NOISE[k]) for k in r.sample(list(NOISE), r.choice([1, 2, 3, 5]))}
    count = r.choice([0, 0, 1, 2]) if noise else r.choice([0, 1, 2, 3, 4, 6, 9, 14])
    kw |= {k: r.choice(SETTINGS[k]) for k in r.sample(list(SETTINGS), count)}
    if r.random() < 0.15:
        k = r.choice(list(WRONG))
        kw[k] = r.choice(WRONG[k])
    if not noise and kw.get("Preset") in ("Placebo", "Very Slow"):
        kw["NoiseProcess"] = 0
    if kw.get("InputType", 0) >= 1:
        video["flag"] = "progressive"
    if args.cuts:
        video["cut"] = True
    return video, kw


def out_of_scope(video, kw, args):
    """Les cas où la référence s'arrête net, ou n'est pas déterministe.

    MVTools divise par ThSCD1 et, pour des blocs qui se recouvrent, par le nombre
    de rangées moins deux ; à Overlap=0, MCompensate relit de la mémoire non
    écrite ; mv.Mask aussi, sous la dernière rangée de blocs, quand la largeur
    est un multiple de 32 (un seul memcpy, qui se chevauche) ; le débruitage
    dépend des plans que FFTW choisit. Au-delà de 8 bits, ShowSettings écrit
    SOvs autrement, à dessein ; et le blanc des premières colonnes ne reste pas
    uni quand le débruitage suit le mouvement, si bien que FFT3DFilter y mêle
    encore l'image d'avant (docs/debruiteurs.md)."""
    noise = args.noise
    if args.bits > 8 and noise:
        denoiser, follows, radius = DENOISERS[kw.get("NoisePreset", "Fast")]
        if kw.get("Denoiser", denoiser) == "fft3df" and kw.get("DenoiseMC", follows) and kw.get("NoiseTR", radius):
            return True
    if args.bits > 8 and kw.get("ShowSettings") and kw.get("SOvs"):
        return True
    if kw.get("ThSCD1") == 0 or (not noise and kw.get("Preset") in ("Placebo", "Very Slow") and "NoiseProcess" not in kw):
        return True
    if kw.get("Overlap") == 0 and (kw.get("SLMode", 2) in (2, 4) or noise):
        return True
    preset = kw.get("Preset", "Slower").title()
    rank = PRESETS.index(preset) if preset in PRESETS else 2
    block = kw.get("BlockSize", 32 if rank > 5 or kw.get("Tuning") == "DV-HD" else 16)
    overlap = kw.get("Overlap", block // (2 if rank < 7 else 4))
    if not 0 <= overlap < block:
        return False
    height = video["h"] + (8 if kw.get("Border") else 0)
    rows, below = divmod(height - overlap, block - overlap)
    masked = kw.get("InputType", 0) > 1 or kw.get("ShutterBlur", 0) > 0
    return overlap > 0 and rows == 2 or masked and video["w"] % 32 == 0 and below > 1


def write_out(d):
    return " ".join(f'{k}="{v}"' if isinstance(v, str) and (" " in v or not v) else f"{k}={v}" for k, v in d.items())


def read_back(text, defaults=()):
    """Ce que `write_out` a écrit."""
    out = dict(defaults)
    for token in shlex.split(text):
        k, v = token.split("=", 1)
        for conv in (int, float, {"True": True, "False": False}.__getitem__):
            try:
                v = conv(v)
                break
            except (ValueError, KeyError):
                pass
        out[k] = v
    return out


# ---------------------------------------------------------------------------
# Les vidéos de synthèse
# ---------------------------------------------------------------------------


@functools.lru_cache(None)
def texture(i, low, high):
    """Le motif de rang i : 256x256 pixels plus ou moins lisses, qui se raccordent à leurs bords, assez répétés pour 1920 colonnes."""
    r = random.Random(i)
    t = [[r.randrange(low, high) for _ in range(256)] for _ in range(256)]
    for _ in range(i % 3 + 1):
        t = [[(row[x - 1] + 2 * row[x] + row[(x + 1) % 256] + 2) // 4 for x in range(256)] for row in t]
        t = [[(t[y - 1][x] + 2 * t[y][x] + t[(y + 1) % 256][x] + 2) // 4 for x in range(256)] for y in range(256)]
    lo, hi = min(map(min, t)), max(map(max, t))
    return [bytes(low + (v - lo) * (high - 1 - low) // (hi - lo) for v in row) * 9 for row in t]


def make_plane(r, w, h, video, low, high):
    """Les images d'un plan : un fond qui glisse, un cache qui passe devant, chaque ligne à l'instant de sa trame."""
    shots = []
    for _ in range(2 if video["cut"] else 1):
        back, front = r.sample(range(6), 2)
        shots.append((texture(back, low, high), texture(front, low, high), r.choice([-3, -1, 0, 1, 2]), r.choice([-2, -1, 0, 1]), r.choice([-4, 0, 3]), r.randrange(w), r.randrange(h)))
    noise = video["noise"]
    grain = bytes(r.randrange(2 * noise + 1) for _ in range(8192 + w)) if noise else None
    out = []
    for n in range(video["frames"]):
        back, front, vx, vy, cx, x0, y0 = shots[1 if video["cut"] and n >= video["frames"] // 2 else 0]
        rows = []
        for y in range(h):
            t = 2 * n + ((y & 1) if video["tff"] else 1 - (y & 1))
            row = bytearray(back[(y + vy * t) % 256][(vx * t) % 256:][:w])
            if y0 // 2 <= y < y0 // 2 + h // 3:
                a = (x0 + cx * t) % w
                b = min(a + w // 3, w)
                row[a:b] = front[y % 256][:b - a]
            if grain:
                d = r.randrange(8192)
                row = bytearray(min(255, max(0, v + g - noise)) for v, g in zip(row, grain[d:d + w]))
            rows.append(bytes(row))
        out.append(b"".join(rows))
    return out


def make_video(video, args):
    """Le clip de VapourSynth."""
    form = str(video["format"])
    fmt = {"420": vs.YUV420P8, "422": vs.YUV422P8, "444": vs.YUV444P8, "mon": vs.GRAY8}[form[:3]]
    num, den = map(int, video["rate"].split(":"))
    r = random.Random(video["seed"])
    blank = core.std.BlankClip(width=video["w"], height=video["h"], format=fmt, length=video["frames"], fpsnum=num, fpsden=den)
    planes = []
    for p in range(blank.format.num_planes):
        w = video["w"] >> (blank.format.subsampling_w if p else 0)
        h = video["h"] >> (blank.format.subsampling_h if p else 0)
        planes.append((w, h, make_plane(r, w, h, video, 60 if p else 16, 200 if p else 236)))

    def fill(n, f):
        g = f.copy()
        for p, (w, h, frames) in enumerate(planes):
            ptr, stride = g.get_write_ptr(p), g.get_stride(p)
            for y in range(h):
                ctypes.memmove(ctypes.c_void_p(ptr.value + y * stride), frames[n][y * w:(y + 1) * w], w)
        return g

    clip = core.std.ModifyFrame(blank, blank, fill)
    if form in SITING:
        clip = core.std.SetFrameProp(clip, prop="_ChromaLocation", intval=SITING[form])
    if args.bits > 8:
        clip = havsfunc_deep.deepen(clip, args.bits)
    if args.noise:
        clip = havsfunc_deep.white_left(clip)
    return core.std.SetFieldBased(clip, 0 if video["flag"] == "progressive" else 2 if video["tff"] else 1)


def pixels(clip):
    """Les images d'un clip, plan après plan, sans ce que VapourSynth laisse au bout des lignes."""
    images = []
    for f in clip.frames(close=True):
        planes = []
        for p in range(clip.format.num_planes):
            w = (f.width >> (clip.format.subsampling_w if p else 0)) * clip.format.bytes_per_sample
            h, stride = f.height >> (clip.format.subsampling_h if p else 0), f.get_stride(p)
            raw = ctypes.string_at(f.get_read_ptr(p), stride * (h - 1) + w)
            planes.append(b"".join(raw[y * stride:y * stride + w] for y in range(h)))
        images.append(b"".join(planes))
    return images


def write_y4m(video, clip, path):
    letter = "p" if video["flag"] == "progressive" else "t" if video["tff"] else "b"
    token, bits = str(video["format"]), clip.format.bits_per_sample
    if bits > 8:
        token = f"mono{bits}" if token == "mono" else f"{token[:3]}p{bits}"
    with open(path, "wb") as f:
        f.write(f"YUV4MPEG2 W{video['w']} H{video['h']} F{video['rate']} I{letter} A1:1 C{token}\n".encode())
        for image in pixels(clip):
            f.write(b"FRAME\n" + image)


# ---------------------------------------------------------------------------
# Les deux calculs et leur comparaison
# ---------------------------------------------------------------------------


def run_havsfunc(clip, kw):
    """(taille et cadence, images), ou (None, raison du refus)."""
    try:
        out = haf.QTGMC(clip, **kw)
        return (out.width, out.height, out.fps.numerator, out.fps.denominator), pixels(out)
    except Exception as e:
        return None, f"{type(e).__name__}: {e}".split("\n")[0][:230]


def run_port(exe, path, kw):
    """(taille et cadence, images), ou (None, raison du refus). `exe` : le programme et ses options."""
    out = os.path.join(os.path.dirname(path), "fuzz_out.y4m")
    try:
        p = subprocess.run([*exe, path, out, "-y", *(f"{k}={v}" for k, v in kw.items())], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=180)
    except subprocess.TimeoutExpired:
        return None, "STUCK"
    if p.returncode:
        lines = [x for x in p.stderr.splitlines() if x.strip()] or ["?"]
        panic = next((" ".join(lines[i:i + 2]) for i, x in enumerate(lines) if "panicked" in x), None)
        return None, f"PANIC: {panic or lines[-1]}"[:230] if panic or p.returncode != 1 else lines[-1][:230]
    with open(out, "rb") as f:
        head = {t[:1]: t[1:] for t in f.readline().decode().split()[1:]}
        w, h, c = int(head["W"]), int(head["H"]), head["C"]
        size = w * h if c.startswith("mono") else w * h + 2 * ((w + 1) // 2 if c[:3] in ("420", "422") else w) * ((h + 1) // 2 if c[:3] == "420" else h)
        if c.startswith("mono") and c != "mono" or c[3:4] == "p" and c[4:].isdigit():
            size *= 2
        frames = []
        while f.readline() == b"FRAME\n":
            frames.append(f.read(size))
    return (w, h, *map(int, head["F"].split(":"))), frames


SAME = ("identical", "refused by both", "accepted on purpose")


def verdict(args, clip, path, kw):
    """Le verdict d'un cas, et ce qui l'explique."""
    # Au-delà de 8 bits, le jeton de y4m ne dit rien de l'emplacement de la chroma.
    site = clip.get_frame(0).props.get("_ChromaLocation") if args.bits > 8 else None
    told = kw if site is None else {"ChromaLoc": SITES[site], **kw}
    (ref, a), (got, b) = run_havsfunc(clip, kw), run_port(args.exe, path, told)
    if got is None and b.startswith(("PANIC", "STUCK")):
        return "panic", b
    if ref is None:
        return ("refused by both" if got is None else "accepted on purpose" if any(s in a for s in SPARED) else "accepted by the port alone"), a
    if got is None:
        return "refused by the port alone", b
    if ref != got or len(a) != len(b):
        return "different shape", f"havsfunc {ref} {len(a)} frames, port {got} {len(b)} frames"
    wrong = [i for i, (x, y) in enumerate(zip(a, b)) if x != y]
    if not wrong:
        return "identical", ""
    read = functools.partial(array.array, "B" if clip.format.bytes_per_sample == 1 else "H")
    gaps = [abs(x - y) for i in wrong for x, y in zip(read(a[i]), read(b[i])) if x != y]
    return "different", f"frames {wrong} of {len(a)}, {len(gaps)} pixels, {max(gaps)} levels at most"


def try_case(args, video, kw):
    """Calcule un cas ; s'il échoue, l'écrit avec les seuls réglages qui comptent."""
    clip = make_video(video, args)
    path = os.path.join(args.work_dir, "fuzz_in.y4m")
    write_y4m(video, clip, path)
    what, why = verdict(args, clip, path, kw)
    if what in SAME:
        return what, ""
    for k in list(kw):
        fewer = {a: b for a, b in kw.items() if a != k}
        if k != "TFF" and not out_of_scope(video, fewer, args):
            again = verdict(args, clip, path, fewer)
            if again[0] == what:
                kw, why = fewer, again[1]
    return what, f"{what}: --video='{write_out(video)}' --settings='{write_out(kw)}'\n      {why}"


def average_frames(clip, weights, scenechange=None, planes=None):
    """AverageFrames de havsfunc, mais qui s'arrête aux changements de plan : r33 passe
    le seuil (28/255) là où le greffon attend oui ou non, et l'entier est nul."""
    if scenechange:
        clip = haf.SCDetect(clip, threshold=scenechange)
    return clip.misc.AverageFrames(weights=weights, scenechange=bool(scenechange), planes=planes)


def load(args):
    """VapourSynth et havsfunc, avec les plans de FFTW figés pour le débruitage."""
    global vs, haf, havsfunc_deep, core
    sys.path[:0] = [args.havsfunc, os.path.dirname(os.path.abspath(__file__))]
    import havsfunc_deep
    import vapoursynth as vs
    if args.noise:
        fftw = ctypes.CDLL(os.path.join(os.path.dirname(vs.__file__), "plugins", "vsrepo", "libfftw3f-3.dll"))
        fftw.fftwf_init_threads()
        fftw.fftwf_make_planner_thread_safe()
        if not fftw.fftwf_import_wisdom_from_filename(os.path.join(os.path.dirname(os.path.abspath(__file__)), "fftwf-wisdom.txt").encode()):
            sys.exit("the wisdom file was refused by FFTW")
    haf = havsfunc_deep.load(args.havsfunc, args.bits)
    core = vs.core
    if args.noise:
        core.num_threads = 1
    if args.cuts:
        haf.AverageFrames = average_frames


def child(args):
    load(args)
    for n in range(args.child, args.count):
        print(f"case {n}", flush=True)
        video, kw = draw(args, n)
        what, text = ("out of scope", "") if out_of_scope(video, kw, args) else try_case(args, video, kw)
        if text:
            print(f"[{n}] {text}", flush=True)
        print(f"verdict {what}", flush=True)


def parent(args):
    """Relance un enfant jusqu'au bout du tirage, et tient le compte."""
    start, end, tally = 0, args.count, {}
    if args.only is not None:
        start, end = args.only, args.only + 1
    options = [a for a in sys.argv[1:] if not a.startswith(("--count", "--only"))]
    while start < end:
        cmd = [sys.executable, "-I", "-X", "utf8", os.path.abspath(__file__), *options, f"--count={end}", f"--child={start}"]
        p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, encoding="utf-8", errors="replace")
        for line in p.stdout:
            if line.startswith("case "):
                start = int(line.split()[1])
            elif line.startswith("verdict "):
                tally[line[8:].strip()] = tally.get(line[8:].strip(), 0) + 1
                start += 1
            else:
                print(line, end="", flush=True)
        if p.wait() or start < end:
            video, kw = draw(args, start)
            print(f"[{start}] the reference crashed (code {p.returncode:#x}): --video='{write_out(video)}' --settings='{write_out(kw)}'", flush=True)
            tally["reference crashed"] = tally.get("reference crashed", 0) + 1
            start += 1
    print("SUMMARY: " + ", ".join(f"{n} {k}" for k, n in sorted(tally.items(), key=lambda x: -x[1])))


def main():
    p = argparse.ArgumentParser(description="Random settings: havsfunc r33 against the port.")
    p.add_argument("havsfunc", help="folder that holds havsfunc.py")
    p.add_argument("exe", type=os.path.abspath, help="the port (qtgmc.exe)")
    p.add_argument("work_dir", help="working folder")
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--count", type=int, default=300)
    p.add_argument("--only", type=int, help="a single case of the draw")
    p.add_argument("--noise", action="store_true", help="draw denoising settings too")
    p.add_argument("--cuts", action="store_true", help="judge --scene-cuts, on videos that change shot")
    p.add_argument("--bits", type=int, default=8, choices=(8, 9, 10, 12, 16), help="bits per component of the videos")
    p.add_argument("--video", help="one given case: its video")
    p.add_argument("--settings", default="TFF=True", help="one given case: its settings")
    p.add_argument("--child", type=int, help=argparse.SUPPRESS)
    args = p.parse_args()
    args.exe = [args.exe, *["--scene-cuts"] * args.cuts]
    os.makedirs(args.work_dir, exist_ok=True)
    if args.video is not None:
        load(args)
        kw = read_back(args.settings)
        plain = {"w": 128, "h": 96, "frames": 4, "format": "420jpeg", "cut": False, "noise": 2, "flag": "progressive", "rate": "25:1", "seed": 1, "tff": kw["TFF"]}
        what, text = try_case(args, read_back(args.video, plain), kw)
        print(text or what)
    elif args.child is None:
        parent(args)
    else:
        child(args)


if __name__ == "__main__":
    main()
