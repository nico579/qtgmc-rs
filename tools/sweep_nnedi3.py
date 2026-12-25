"""Sweep NNEDI3: znedi3 r3.3 against the port, over every parameter QTGMC can hand it (NNSize, NNeurons,
EdiQual, pscrn), plus the ChromaEdi='nnedi3' path of QTGMC_Interpolate: 354 cases.

It needs a Python with VapourSynth and the plugins znedi3 and BestSource (bs), and the port (cargo build
--release), rebuilt before every sweep: otherwise the old one is judged. Each case compares four fields, two
frames of SOURCE cropped to 320x240; outputs that differ are copied to WORK_DIR.

Usage: python -I tools/sweep_nnedi3.py SOURCE target/release/qtgmc.exe target/release/y4mdiff.exe WORK_DIR
"""
import itertools
import os
import shutil
import subprocess
import sys

import vapoursynth as vs

core = vs.core
src, exe, diff, tmp = sys.argv[1:5]
exe, diff = os.path.abspath(exe), os.path.abspath(diff)  # CreateProcess de Windows
# Deux images, recadrées au centre : quatre trames, de quoi couvrir bords et détails.
clip = core.bs.VideoSource(src)[:2].std.CropAbs(width=320, height=240, left=200, top=160)
inp = os.path.join(tmp, "sweep_in.y4m")
with open(inp, "wb") as f:
    clip.output(f, y4m=True)
rpath, opath = os.path.join(tmp, "sweep_ref.y4m"), os.path.join(tmp, "sweep_out.y4m")


def compare(label, ref, args):
    with open(rpath, "wb") as f:
        ref.output(f, y4m=True)
    run = subprocess.run([exe, inp, opath, "-y", "TFF=True", "--stage", "edi", *args], capture_output=True, text=True)
    if run.returncode != 0:
        print(f"{label}: the port FAILED: {run.stderr.strip()}", flush=True)
        return False
    out = subprocess.run([diff, rpath, opath], capture_output=True, text=True).stdout.strip().splitlines()
    ok = bool(out) and out[-1].endswith("identical")
    print(f"{label}: {out[-1] if out else '?'}", flush=True)
    if not ok:
        name = label.replace(" ", "_").replace("=", "")
        shutil.copy(rpath, os.path.join(tmp, f"fail_{name}_ref.y4m"))
        shutil.copy(opath, os.path.join(tmp, f"fail_{name}_out.y4m"))
    return ok


nnedi3 = core.znedi3.nnedi3
fails = []
for nsize, nns, qual, pscrn in itertools.product(range(7), range(5), (1, 2), range(5)):
    label = f"nsize={nsize} nns={nns} qual={qual} pscrn={pscrn}"
    ref = nnedi3(clip, field=3, planes=[0, 1, 2], nsize=nsize, nns=nns, qual=qual, pscrn=pscrn)
    args = [f"NNSize={nsize}", f"NNeurons={nns}", f"EdiQual={qual}", f"pscrn={pscrn}"]
    if not compare(label, ref, args):
        fails.append(label)

# ChromaEdi='nnedi3' : luma par les réglages de QTGMC, chroma par nsize=4, nns=0,
# qual=1, avec le pscrn de QTGMC (havsfunc, QTGMC_Interpolate).
for nsize, nns, qual, pscrn in [(1, 1, 1, 2), (4, 0, 2, 1), (6, 3, 1, 0), (2, 4, 2, 4)]:
    label = f"ChromaEdi nsize={nsize} nns={nns} qual={qual} pscrn={pscrn}"
    luma = nnedi3(clip, field=3, planes=[0], nsize=nsize, nns=nns, qual=qual, pscrn=pscrn)
    chroma = nnedi3(clip, field=3, planes=[1, 2], nsize=4, nns=0, qual=1, pscrn=pscrn)
    ref = core.std.ShufflePlanes([luma, chroma], planes=[0, 1, 2], colorfamily=clip.format.color_family)
    args = [f"NNSize={nsize}", f"NNeurons={nns}", f"EdiQual={qual}", f"pscrn={pscrn}", "ChromaEdi=nnedi3"]
    if not compare(label, ref, args):
        fails.append(label)

print(f"SUMMARY: {len(fails)} different", flush=True)
for f in fails:
    print("  " + f)
