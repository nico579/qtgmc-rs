# QTGMC de havsfunc r33, ou celui de vs-jetpack, pour le banc de vitesse (tools/bench_speed.py).
#
#     vspipe -c y4m -a src=ENTRÉE -a n=200 -a havs=DOSSIER_HAVSFUNC
#            -a args="Preset=Fast TR2=1" tools/qtgmc_bench.vpy SORTIE
#
# ENTRÉE est lue par BestSource (y4m ou capture) ; -a start=N saute N images,
# -a crop=L:H:X:Y recadre comme le filtre crop de ffmpeg. Les réglages suivent
# la syntaxe de tools/cases : Clé=Valeur, convertis comme dans
# tools/compare_havsfunc.py, et TFF=True est ajouté.
#
# Avec -a jetpack=DOSSIER, c'est vs-jetpack qui travaille, aux mêmes réglages. L'un de ses auteurs publie de quoi
# les traduire, qtgmc_convert.py (https://github.com/emotion3459/qtgmc-convert) : DOSSIER est celui où on l'a mis.
import shlex
import sys

import vapoursynth as vs


def value(v):
    if v in ("True", "False"):
        return v == "True"
    for conv in (int, float):
        try:
            return conv(v)
        except ValueError:
            pass
    return v


opts = globals()
kwargs = {"TFF": True}
for kv in shlex.split(opts.get("args", "")):
    k, v = kv.split("=", 1)
    kwargs[k] = value(v)
start = int(opts.get("start", 0))
clip = vs.core.bs.VideoSource(src)[start:start + int(n)]  # noqa: F821 (src, n et havs viennent de vspipe -a)
if "crop" in opts:
    w, h, x, y = (int(c) for c in opts["crop"].split(":"))
    clip = clip.std.Crop(left=x, right=clip.width - x - w, top=y, bottom=clip.height - y - h)
if "jetpack" in opts:
    sys.path.insert(0, opts["jetpack"])
    from qtgmc_convert import qtgmc_convert
    from vsdeinterlace import QTempGaussMC

    tff = kwargs.pop("TFF")
    out = QTempGaussMC(**qtgmc_convert(**kwargs)).deinterlace(clip, tff=tff)
else:
    sys.path.insert(0, havs)  # noqa: F821
    import havsfunc

    out = havsfunc.QTGMC(clip, **kwargs)
out.set_output()
