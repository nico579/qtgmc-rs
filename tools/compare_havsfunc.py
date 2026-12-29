"""Compare the port with the QTGMC of havsfunc r33, setting by setting, on the same frames.

A case is a set of Key=Value settings under the names havsfunc gives them, one line of the CASES file
(quoted and commented as in a shell: Preset="Very Fast" TR2=3  # why). The port gets it as is; havsfunc
gets it converted (True/False, integers, reals, strings otherwise). TFF=True is added. Without a CASES
file, the presets are compared.

It needs the Python of the reference environment (VapourSynth with havsfunc r33, its plugins and
BestSource) and the port, rebuilt before every session: otherwise the old one is judged. Outputs that
differ are copied to WORK_DIR.

The denoising of QTGMC (NoiseProcess) goes through dfttest or FFT3DFilter, which do their transforms with
FFTW. FFTW chooses its algorithm by timing the machine: their output changes from one process to the next,
and from one run to the next when VapourSynth computes in parallel. So the shared library they load is given
a fixed "wisdom" beforehand (tools/fftwf-wisdom.txt), read after the same thread initialisation as theirs,
or FFTW would refuse it; and the cases that denoise run on a single thread. With --export-wisdom, the wisdom
is written again at the end, frozen plans included: to be done when a new case asks for a transform of
another size; the plans already frozen do not change. To start afresh, delete the file first.

FFT3DFilter R2 also has a defect: it mirrors the left margin of each line before copying the line there, so
that its first ten columns depend on the frame processed just before. The port does the right computation
(see docs/debruiteurs.md). With --white-left, the first 64 columns of the source (32 for subsampled chroma)
are painted white: what the defect reads is then worth what the right mirror puts there, and the reference
becomes deterministic again. This is how tools/cases/fft3d.txt is run. Above 8 bits, DenoiseMC=True still
differs by one level in those ten columns: the windows of MCompensate do not always add up to one, and white
comes out of it a little less white.

With --scene-cuts, the option of the same name is judged. havsfunc hands AverageFrames the scene-change
threshold (28/255) where the plugin expects yes or no: as an integer it is zero, and the average runs across
the cuts. Here it is given back the "yes" it meant.

With --bits 10 (up to 16), a source of 8 bits is brought to that depth first, and the bits it lacks are filled
with a pattern, so that no filter finds them empty. A deeper source is taken as it is. havsfunc makes four
mistakes of scale above 8 bits, and znedi3 one: tools/havsfunc_deep.py corrects them, and nothing else (see
docs/ecarts.md).

Usage: python -I tools/compare_havsfunc.py SOURCE FRAMES HAVSFUNC_DIR \\
           target/release/qtgmc.exe target/release/y4mdiff.exe WORK_DIR [CASES]
           [--bits N] [--export-wisdom] [--white-left] [--scene-cuts]
"""
import argparse
import ctypes
import os
import shlex
import shutil
import subprocess
import sys
import time

parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
for name in ("source", "frames", "havsfunc_dir", "qtgmc", "y4mdiff", "work_dir"):
    parser.add_argument(name)
parser.add_argument("cases", nargs="?")
parser.add_argument("--bits", type=int, default=8)
for name in ("--export-wisdom", "--white-left", "--scene-cuts"):
    parser.add_argument(name, action="store_true")
given = parser.parse_args()
export_wisdom, white_left, scene_cuts = given.export_wisdom, given.white_left, given.scene_cuts
src, nframes, havs_dir, tmp, cases_path = given.source, given.frames, given.havsfunc_dir, given.work_dir, given.cases
exe, diff = os.path.abspath(given.qtgmc), os.path.abspath(given.y4mdiff)  # CreateProcess de Windows
sys.path[:0] = [havs_dir, os.path.dirname(os.path.abspath(__file__))]

import havsfunc_deep  # noqa: E402
import vapoursynth as vs  # noqa: E402

# La sagesse de FFTW, relue avant que les greffons ne chargent la bibliothèque
# (voir plus haut). Sans elle dans l'environnement, rien ne change.
WISDOM = os.path.join(os.path.dirname(os.path.abspath(__file__)), "fftwf-wisdom.txt")
fftw_path = os.path.join(os.path.dirname(vs.__file__), "plugins", "vsrepo", "libfftw3f-3.dll")
fftw = ctypes.CDLL(fftw_path) if os.path.exists(fftw_path) else None
if fftw is not None:
    fftw.fftwf_init_threads()
    fftw.fftwf_make_planner_thread_safe()
    if os.path.exists(WISDOM) and not fftw.fftwf_import_wisdom_from_filename(WISDOM.encode()):
        sys.exit(f"{WISDOM}: refused by FFTW (another machine, or another version of FFTW?)")

core = vs.core
threads = core.num_threads
clip = core.bs.VideoSource(src)[:int(nframes)]
bits = max(given.bits, clip.format.bits_per_sample)

haf = havsfunc_deep.load(havs_dir, bits)
if scene_cuts:
    def average_frames(clip, weights, scenechange=None, planes=None):
        if scenechange:
            clip = haf.SCDetect(clip, threshold=scenechange)
        return clip.misc.AverageFrames(weights=weights, scenechange=bool(scenechange), planes=planes)

    haf.AverageFrames = average_frames
if bits > clip.format.bits_per_sample:
    clip = havsfunc_deep.deepen(clip, bits)
if white_left:
    clip = havsfunc_deep.white_left(clip)
inp = os.path.join(tmp, "bench_in.y4m")
with open(inp, "wb") as f:
    clip.output(f, y4m=True)

# VapourSynth écrit toujours « Ip » (progressif) et « C420 » (chroma centrée). Le port lit ces jetons :
# on y reporte l'ordre des trames et l'emplacement de la chroma que havsfunc, lui, trouve dans les
# propriétés du clip. Sans le premier, Border=True diffère quand la source se dit entrelacée ; sans le
# second, une source à chroma à gauche diffère dès que zimg la redimensionne (SrchClipPP=1). Si la
# source se tait, VapourSynth suppose la chroma à gauche.
props = clip.get_frame(0).props
order, loc = props.get("_FieldBased", 0), props.get("_ChromaLocation")
tokens = {"Ip": ("Ip", "Ib", "It")[order]}
if clip.format.subsampling_h == 1:
    tokens["C420"] = {1: "C420jpeg", 2: "C420paldv"}.get(loc, "C420mpeg2")
with open(inp, "rb") as f:
    data = f.read()
end = data.index(b"\n")
head = [tokens.get(token, token) for token in data[:end].decode("ascii").split(" ")]
with open(inp, "wb") as f:
    f.write(" ".join(head).encode("ascii") + data[end:])
# En 4:2:2, et au-delà de 8 bits, le jeton ne dit rien de cet emplacement.
siting = []
if clip.format.subsampling_w == 1 and (clip.format.subsampling_h == 0 or bits > 8):
    siting = ["ChromaLoc=" + ("left", "center", "top_left", "top", "bottom_left", "bottom")[loc or 0]]
rpath, opath = os.path.join(tmp, "bench_ref.y4m"), os.path.join(tmp, "bench_out.y4m")

DEFAULT = ['Preset=Slower', 'Preset=Slow', 'Preset=Medium', 'Preset=Fast', 'Preset=Faster', 'Preset="Very Fast"',
           'Preset="Super Fast"', 'Preset="Ultra Fast"', 'Preset=Draft']


def value(v):
    if v in ("True", "False"):
        return v == "True"
    for conv in (int, float):
        try:
            return conv(v)
        except ValueError:
            pass
    return v


def rate(path):
    """La cadence d'un fichier y4m, telle que son en-tête l'écrit (25:1)."""
    with open(path, "rb") as f:
        head = f.readline().decode("ascii").split()
    return next((t[1:] for t in head if t.startswith("F")), "?")


def noisy(kwargs):
    """Un cas qui débruite : NoiseProcess, ou ce qui l'active par défaut (les
    préréglages Very Slow et Placebo, les raccourcis et la restauration)."""
    if "NoiseProcess" in kwargs:
        return kwargs["NoiseProcess"] > 0
    keys = ("EZDenoise", "EZKeepGrain", "GrainRestore", "NoiseRestore", "ShowNoise")
    return kwargs.get("Preset") in ("Very Slow", "Placebo") or any(kwargs.get(k, 0) for k in keys)


def compare(args):
    """Rend le verdict d'un cas : identical, different, not ported ou failed."""
    label = " ".join(args)
    kwargs = {"TFF": True}
    for kv in args:
        k, v = kv.split("=", 1)
        kwargs[k] = value(v)
    core.num_threads = 1 if noisy(kwargs) else threads
    t0 = time.perf_counter()
    try:
        ref = haf.QTGMC(clip, **kwargs)
        with open(rpath, "wb") as f:
            ref.output(f, y4m=True)
        # Le graphe de havsfunc et son cache d'images sont libérés avant que le
        # port tourne, pour que les deux programmes ne tiennent pas la mémoire en
        # même temps : au quart de pixel (SubPel=4), chaque clip de MSuper pèse
        # seize fois l'image.
        del ref
    except Exception as e:  # une erreur de havsfunc ou d'un greffon
        print(f"{label}: havsfunc FAILED: {e}", flush=True)
        return "failed"
    t1 = time.perf_counter()
    # Le port écrit ses messages en UTF-8, que Windows ne lit pas par défaut.
    options = ["--scene-cuts"] * scene_cuts
    run = subprocess.run([exe, *options, inp, opath, "-y", "TFF=True", *siting, *args], capture_output=True, text=True,
                         encoding="utf-8", errors="replace")
    t2 = time.perf_counter()
    if run.returncode != 0:
        err = run.stderr.strip().splitlines()[-1] if run.stderr.strip() else "?"
        verdict = "not ported" if "is not ported" in err else "failed"
        print(f"{label}: {verdict}: {err}", flush=True)
        return verdict
    out = subprocess.run([diff, rpath, opath], capture_output=True, text=True).stdout.strip().splitlines()
    same = bool(out) and out[-1].endswith("identical")
    print(f"{label}: {out[-1] if out else '?'} (havsfunc {t1 - t0:.1f} s, port {t2 - t1:.1f} s)", flush=True)
    # y4mdiff ne compare que les images : la cadence se lit dans l'en-tête.
    rate_ref, rate_out = rate(rpath), rate(opath)
    if rate_ref != rate_out:
        print(f"    frame rate: havsfunc {rate_ref}, port {rate_out}", flush=True)
        same = False
    if not same:
        for line in out[:-1]:
            print("    " + line, flush=True)
        name = "".join(c if c.isalnum() else "_" for c in label)
        shutil.copy(rpath, os.path.join(tmp, f"fail_{name}_ref.y4m"))
        shutil.copy(opath, os.path.join(tmp, f"fail_{name}_out.y4m"))
    return "identical" if same else "different"


if cases_path:
    with open(cases_path, encoding="utf-8") as f:
        lines = [ln for ln in f if ln.strip() and not ln.lstrip().startswith("#")]
else:
    lines = DEFAULT
tally = {}
for line in lines:
    verdict = compare(shlex.split(line, comments=True))
    tally.setdefault(verdict, []).append(line.strip())
print("SUMMARY: " + ", ".join(f"{len(v)} {k}" for k, v in tally.items()), flush=True)
if export_wisdom and fftw is not None:
    written = fftw.fftwf_export_wisdom_to_filename(WISDOM.encode())
    print(f"FFTW's wisdom {'written' if written else 'NOT written'} to {WISDOM}")
for k in ("different", "failed"):
    for line in tally.get(k, []):
        print(f"  {k}: {line}")
