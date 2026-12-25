"""havsfunc r33 brought back, piece by piece, to the script of -Vit- (QTGMC 3.33, May 2012).

While carrying QTGMC over to VapourSynth, havsfunc changed a few places of the computation (docs/ecarts.md
lists them). This tool reads havsfunc, puts back what the original did, and computes the output: each
difference can then be weighed. The file of havsfunc is not modified, and the AviSynth script is not run.

PIECES is "none" (r33 as it is, hence the bytes of the port), "all", or a comma-separated list:

    cuts        the average of TR0 stops at scene changes (--scene-cuts of the port)
    brightness  the search clip keeps its brightness: no DitherLumaRebuild
    margin      a margin of 8 pixels around the frame, not of one block
    nine        the repairs take the average of nine points, RemoveGrain(20)
    bell        the Gaussian blurs reach four neighbours on both sides: fmtconv drops the last one of one side
    lambda      ShutterBlur 2 and 3 refine the vectors with Lambda, not rLambda

It needs the Python of the reference environment, like compare_havsfunc.py.

Usage: python -X utf8 tools/havsfunc_original.py SOURCE.y4m OUTPUT.y4m HAVSFUNC_DIR PIECES [Setting=value ...]
"""
import os
import sys
import types

import vapoursynth as vs

PIECES = ("cuts", "brightness", "margin", "nine", "bell", "lambda")


def replace(text, old, new):
    """Remplace la seule occurrence de old : si havsfunc n'est pas r33, on s'arrête."""
    if text.count(old) != 1:
        sys.exit(f"this havsfunc is not revision 33: {text.count(old)} times \"{old.strip()}\"")
    return text.replace(old, new)


def restore_margin(text):
    """Ce que les blocs ne couvrent pas, ou 8 pixels, comme dans QTGMC-3.33.avsi."""
    left = "{0} - (({0} - Overlap) // (BlockSize - Overlap) * (BlockSize - Overlap) + Overlap)"
    text = replace(text, "    hpad = BlockSize\n", f"    hpad = max(8, {left.format('w')})\n")
    return replace(text, "    vpad = BlockSize\n", f"    vpad = max(8, {left.format('h')})\n")


def restore_nine_points(text):
    """QTGMC_inflate et QTGMC_deflate de l'original, dans KeepOnlyBobShimmerFixes seulement."""
    start = text.index("def QTGMC_KeepOnlyBobShimmerFixes")
    end = text.index("\ndef ", start)
    body = text[start:end].replace(".std.Inflate(planes=planes)", ".nine('max', planes)")
    body = body.replace(".std.Deflate(planes=planes)", ".nine('min', planes)")
    return text[:start] + body + text[end:]


def nine_points(clip, op, planes):
    """Le minimum ou le maximum de chaque point et de la moyenne des neuf qui l'entourent."""
    count = clip.format.num_planes
    mean = clip.rgvs.RemoveGrain(mode=[20 if p in planes else 0 for p in range(count)])
    return vs.core.std.Expr([clip, mean], [f"x y {op}" if p in planes else "" for p in range(count)])


def symmetric_blur(resize):
    """Le Resize de havsfunc, dont le noyau gaussien garde ses quatre voisins de chaque côté."""
    def blur(clip, w, h, *args, kernel=None, a1=None, **rest):
        if kernel != "gauss":
            return resize(clip, w, h, *args, kernel=kernel, a1=a1, **rest)
        bell = [round(1000 * 2 ** (-a1 / 10 * k * k)) for k in range(-4, 5)]
        wide = clip.fmtc.bitdepth(bits=16).std.Convolution(bell, mode="h").std.Convolution(bell, mode="v")
        return wide.fmtc.bitdepth(bits=clip.format.bits_per_sample, dmode=1)

    return blur


def original(havs_dir, pieces):
    """Le module havsfunc, une fois les pièces remises."""
    path = os.path.join(havs_dir, "havsfunc.py")
    with open(path, encoding="utf-8") as f:
        text = f.read()
    if "brightness" in pieces:
        text = replace(text, "srchSuper = DitherLumaRebuild(srchClip, s0=1, chroma=ChromaMotion).mv.Super(",
                       "srchSuper = srchClip.mv.Super(")
    if "margin" in pieces:
        text = restore_margin(text)
    if "nine" in pieces:
        text = restore_nine_points(text)
        vs.VideoNode.nine = nine_points
    if "lambda" in pieces:
        text = replace(text, "**{'lambda': rLambda}", "**{'lambda': Lambda}")
    module = types.ModuleType("havsfunc")
    module.__file__ = path
    sys.path.insert(0, havs_dir)  # ses modules mvsfunc et adjust
    exec(compile(text, path, "exec"), module.__dict__)
    if "bell" in pieces:
        module.Resize = symmetric_blur(module.Resize)
    if "cuts" in pieces:

        def average_frames(clip, weights, scenechange=None, planes=None):
            if scenechange:
                clip = module.SCDetect(clip, threshold=scenechange)
            return clip.misc.AverageFrames(weights=weights, scenechange=bool(scenechange), planes=planes)

        module.AverageFrames = average_frames
    return module


def value(text):
    """True, False, un entier, un réel, ou le texte lui-même."""
    if text in ("True", "False"):
        return text == "True"
    for kind in (int, float):
        try:
            return kind(text)
        except ValueError:
            pass
    return text


def main():
    if len(sys.argv) < 5:
        sys.exit(__doc__)
    source, output, havs_dir, wanted = sys.argv[1:5]
    pieces = {"none": (), "all": PIECES}.get(wanted, wanted.split(","))
    unknown = [p for p in pieces if p not in PIECES]
    if unknown:
        sys.exit(f"unknown piece: {', '.join(unknown)} (expected: none, all, {', '.join(PIECES)})")
    settings = {"TFF": True} | {k: value(v) for k, v in (a.split("=", 1) for a in sys.argv[5:])}
    clip = original(havs_dir, pieces).QTGMC(vs.core.bs.VideoSource(source), **settings)
    with open(output, "wb") as f:
        clip.output(f, y4m=True)


main()
