# Le désentrelacement sous VapourSynth, pour le banc.
#
#     vspipe -c y4m -a src=FILM -a n=IMAGES -a who=havsfunc -a preset=Slower -a card=nnedi3vk -a device=0 banc.vpy SORTIE
#
# who    havsfunc : QTGMC de havsfunc r33, celui que qtgmc reproduit
#        jetpack  : QTempGaussMC de vs-jetpack, sa réécriture d'aujourd'hui, aux réglages traduits par son auteur
#        nnedi3   : NNEDI3 seul, l'étape que chacun confie à la carte
# card   vide (processeur, par znedi3), nnedi3vk (Vulkan) ou sneedif (OpenCL)
import os
import sys
import types

import vapoursynth as vs

core = vs.core
get = globals().get
HERE = os.path.dirname(os.path.abspath(__file__))
WORK = get("work", HERE)
who, card, preset, device = get("who", "havsfunc"), get("card", ""), get("preset", "Slower"), int(get("device", 0))
if int(get("threads", 0)):
    core.num_threads = int(get("threads"))
streams = int(get("streams", 0))
clip, n = core.bs.VideoSource(get("src"), cachemode=2, cachepath=WORK), int(get("n"))
clip = clip.std.Loop(-(-n // len(clip)))[:n]  # un film plus court que n images est repris au début


def on_card(clip, field, device=device, **k):
    """NNEDI3 sur la carte, par le greffon demandé : les mêmes réglages, sous les noms de chacun."""
    k = {a: v for a, v in k.items() if a in ("planes", "nsize", "nns", "qual", "etype", "pscrn")}
    if card == "nnedi3vk":
        return core.nnedi3vk.NNEDI3(clip, field=field, device_index=device, num_streams=streams or 2, **k)
    return core.sneedif.NNEDI3(clip, field=field, device=device, **k)


# Quatre petits services que havsfunc demande à fmtconv et à misc, qui ne sont pas publiés pour le Mac : ils sont rendus
# ici par VapourSynth lui-même. L'image change d'un rien, la quantité de calcul non.
def bob(clip, b=1 / 3, c=1 / 3, tff=None):
    return clip.resize.Bob(filter="bicubic", tff=tff, filter_param_a=b, filter_param_b=c)


def gauss(src, w, h, kernel=None, a1=None, **k):
    if kernel != "gauss" or (w, h) != (src.width, src.height):
        raise vs.Error("banc.vpy : ce réglage demande fmtconv")
    # Huit poids, de -3 à +4, et seize bits en chemin, comme fmtconv.
    weights = [0] + [round(1023 * 2 ** (-a1 / 10 * x * x)) for x in range(-3, 5)]
    deep = src.format.replace(bits_per_sample=16).id
    return src.resize.Point(format=deep).std.Convolution(weights, mode="hv").resize.Point(format=src.format.id)


def scene_changes(clip, threshold=None):
    after = core.std.PlaneStats(clip, clip[1:] + clip[-1:])  # ce qui change d'une image à la suivante
    before = after[:1] + after[:-1]
    marked = [clip.std.SetFrameProps(_SceneChangePrev=p, _SceneChangeNext=n) for p in (0, 1) for n in (0, 1)]

    def choose(n, f):
        p, q = (x.props["PlaneStatsDiff"] > threshold for x in f)
        return marked[2 * p + q]

    return core.std.FrameEval(clip, choose, prop_src=[before, after], clip_src=marked)


def average(clip, weights, scenechange=None, planes=None):
    if scenechange:
        clip = scene_changes(clip, scenechange)
    return core.std.AverageFrames(clip, weights=weights, scenechange=bool(scenechange), planes=planes)


if who == "nnedi3":
    window = dict(nsize=1, nns=1, qual=1, pscrn=2)
    out = on_card(clip, 3, **window) if card else core.znedi3.nnedi3(clip, field=3, **window)
elif who == "havsfunc":
    sys.path.insert(0, os.path.join(HERE, "havs"))
    # havsfunc ne connaît que NNEDI3CL, que VapourSynth 82 ne charge plus : on lui donne à la place le greffon demandé.
    # EEDI3CL, qu'il réclame avec, ne sert pas à ce réglage. Rien d'autre n'est changé.
    code = open(os.path.join(HERE, "havs", "havsfunc.py"), encoding="utf-8").read()
    swaps = [("core.nnedi3cl.NNEDI3CL", "_on_card"), ("core.eedi3m.EEDI3CL", "_on_card")]
    poor = int(get("mac", 0)) or not all(hasattr(core, p) for p in ("fmtc", "misc", "rgvs", "eedi3m"))
    if poor:
        swaps += [("core.rgvs.", "core.zsmooth."), ("core.eedi3m.EEDI3 if hasattr(core, 'eedi3m') else core.eedi3.eedi3", "_on_card")]
    for a, b in swaps:
        assert code.count(a) >= 1, a
        code = code.replace(a, b)
    haf = sys.modules["havsfunc"] = types.ModuleType("havsfunc")
    haf._on_card = on_card
    exec(compile(code, "havsfunc.py", "exec"), haf.__dict__)
    if poor:
        haf.__dict__.update(Bob=bob, Resize=gauss, SCDetect=scene_changes, AverageFrames=average)
    out = haf.QTGMC(clip, TFF=True, Preset=preset, **(dict(opencl=True, device=device) if card else {}))
else:
    sys.path.insert(0, os.path.join(HERE, "havs"))
    import warnings

    warnings.simplefilter("ignore")
    from qtgmc_convert import qtgmc_convert
    from vsdeinterlace import QTempGaussMC

    settings = qtgmc_convert(Preset=preset)
    if card:
        # vs-jetpack a son interrupteur pour cela, NNEDI3(gpu=True), mais il prend toujours la première carte.
        import vsaa

        vsaa.NNEDI3._deinterlacer_function = property(lambda self: lambda clip, field, dh, **k: on_card(clip, field, **k))
    out = QTempGaussMC(**settings).deinterlace(clip.std.SetFrameProps(_FieldBased=2), tff=True)
out.set_output()
