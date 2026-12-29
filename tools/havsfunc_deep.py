"""havsfunc r33 above 8 bits: the judge that compare_havsfunc.py and fuzz_havsfunc.py share.

r33 makes four mistakes of scale above 8 bits, and znedi3 one. docs/ecarts.md says which, and how we know. They are
corrected here, and nothing else is.
"""
import os
import sys
import types

import vapoursynth as vs

# Ce que havsfunc r33 compte mal au-delà de 8 bits, et ce qu'il faut lire à la place.
CORRECTIONS = [
    # scale() allonge les seuils de 257 sur 16 bits, quand le milieu s'est déplacé de 256.
    ("return cround(value * peak / 255) if peak != 1 else value / 255", "return cround(value * (peak + 1) / 256)"),
    # 129 et 127 ne sont pas des grandeurs : ils demandent de quel côté du milieu est la différence.
    ("{scale(129, peak)} < x y", "{neutral + 1} < x y"),
    ("{scale(127, peak)} > x y", "{neutral - 1} > x y"),
    # FFT3DFilter tronque ce qu'il rend : il perd un demi-niveau de sa profondeur à lui.
    ("noiseCentre = 128.5 * 2 ** (Input.format.bits_per_sample - 8) if", "noiseCentre = neutral + 0.5 if"),
    # Et il compte la force du bruit en niveaux de cette profondeur, quand Sigma est en niveaux de 8 bits.
    ("FFT3DFilter(sigma=Sigma,", "FFT3DFilter(sigma=Sigma * (peak + 1) / 256,"),
    # znedi3 s'arrête à 65535, quelle que soit la profondeur. On l'arrête au blanc.
    ("core.znedi3.nnedi3 if", "nnedi3_to_white if"),
]


def load(havs_dir, bits):
    """The module havsfunc of that folder, for clips of that many bits: as it is up to 8, corrected above."""
    if bits == 8:
        import havsfunc
        return havsfunc
    with open(os.path.join(havs_dir, "havsfunc.py"), encoding="utf-8") as f:
        text = f.read()
    for wrong, right in CORRECTIONS:
        if text.count(wrong) != (3 if "znedi3" in wrong else 1):
            sys.exit(f"havsfunc.py is not the expected r33: {wrong}")
        text = text.replace(wrong, right)
    white = (1 << bits) - 1
    module = types.ModuleType("havsfunc")
    module.nnedi3_to_white = lambda clip, **args: clip.znedi3.nnedi3(**args).std.Expr(f"x {white} min")
    exec(compile(text, "havsfunc.py", "exec"), module.__dict__)
    return module


def deepen(clip, bits):
    """An 8-bit clip, on more bits: those it lacks are filled with a pattern that no filter can find empty."""
    level, pixels = 1 << (bits - 8), clip.format.replace(bits_per_sample=bits)
    return clip.akarin.Expr(f"x {level} * X 37 * Y 101 * + N 59 * + x 17 * + {level} % +", format=pixels.id)


def white_left(clip):
    """The clip with its first 64 columns painted white, 32 for subsampled chroma (see docs/debruiteurs.md)."""
    white = clip.std.BlankClip(width=64, color=[(1 << clip.format.bits_per_sample) - 1] * clip.format.num_planes)
    return vs.core.std.StackHorizontal([white, clip.std.Crop(left=64)]).std.CopyFrameProps(clip)
