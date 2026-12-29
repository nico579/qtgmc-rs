"""The compiled plugin, tried in a real host.

    python tools/check_plugin.py LIBRARY [PROGRAM FILM.y4m [FILM.y4m ...]]

LIBRARY is the plugin, under any of its names: qtgmc_rs.dll, libqtgmc_rs.so, libqtgmc_rs.dylib and QTGMC.ofx are the
same file. Every case of tools/cases/images.txt is asked of it inside VapourSynth, which `pip install vapoursynth`
brings on every system, and of PROGRAM, the command line tool: the frames must be the same, byte for byte. The films
are those that `cargo test --test images` leaves in target/tmp. With LIBRARY alone, we only see that hosts can open it.

At the door of the editors, we only ring: the file must introduce its plugin the way an OpenFX host expects. What lies
behind is tried by `cargo test -p qtgmc-plugin`, which plays the editor.
"""

import ctypes
import shlex
import subprocess
import sys
from pathlib import Path

import vapoursynth as vs

CASES = Path(__file__).with_name("cases") / "images.txt"
CHROMA = {"420": (1, 1), "422": (1, 0), "444": (0, 0)}
FIELDS = {"p": vs.FIELD_PROGRESSIVE, "b": vs.FIELD_BOTTOM, "t": vs.FIELD_TOP}


class OfxPlugin(ctypes.Structure):
    """What a file says of a plugin, in ofxCore.h."""
    _fields_ = [("api", ctypes.c_char_p), ("api_version", ctypes.c_int), ("identifier", ctypes.c_char_p),
                ("major", ctypes.c_uint), ("minor", ctypes.c_uint), ("set_host", ctypes.c_void_p),
                ("main_entry", ctypes.c_void_p)]


def ring(library):
    """The plugin that the file introduces to editors."""
    file = ctypes.CDLL(str(library))
    file.OfxGetPlugin.restype = ctypes.POINTER(OfxPlugin)
    assert file.OfxGetNumberOfPlugins() == 1
    plugin = file.OfxGetPlugin(0).contents
    assert (plugin.api, plugin.api_version) == (b"OfxImageEffectPluginAPI", 1)
    return plugin.identifier.decode()


def open_film(path):
    """The y4m film as a clip, in memory."""
    header, _, body = Path(path).read_bytes().partition(b"\n")
    tags = {tag[:1]: tag[1:] for tag in header.decode().split()[1:]}
    rate, scale = map(int, tags["F"].split(":"))
    form, depth = tags["C"][:3], tags["C"][4:] if tags["C"][3:4] == "p" else ""
    bits = int(depth) if depth.isdigit() else 8  # 422p10, but also 420paldv
    form = vs.core.query_video_format(vs.YUV, vs.INTEGER, bits, *CHROMA[form])
    blank = vs.core.std.BlankClip(width=int(tags["W"]), height=int(tags["H"]), format=form.id,
                                  length=1, fpsnum=rate, fpsden=scale)
    # In bytes, and in lines.
    sizes = [((blank.width >> form.subsampling_w * (plane > 0)) * form.bytes_per_sample,
              blank.height >> form.subsampling_h * (plane > 0)) for plane in range(form.num_planes)]
    step = len(b"FRAME\n") + sum(width * height for width, height in sizes)

    def draw(n, f):
        frame, at = f.copy(), n * step + len(b"FRAME\n")
        for plane, (width, height) in enumerate(sizes):
            to, stride = ctypes.cast(frame.get_write_ptr(plane), ctypes.c_void_p).value, frame.get_stride(plane)
            for y in range(height):
                ctypes.memmove(to + y * stride, body[at:at + width], width)
                at += width
        return frame

    clip = blank * (len(body) // step)
    clip = clip.std.ModifyFrame(clip, draw)
    return clip.std.SetFieldBased(FIELDS[tags["I"]]) if "I" in tags else clip


def value(text):
    """A setting, as a script would write it."""
    if text in ("True", "False"):
        return text == "True"
    for number in (int, float):
        try:
            return number(text)
        except ValueError:
            pass
    return text


def from_plugin(clip, words):
    settings = {"TFF": True} | {key: value(text) for key, text in (word.split("=", 1) for word in words)}
    frames = vs.core.qtgmc.QTGMC(clip, **settings).frames(close=True)
    return b"".join(b"FRAME\n" + b"".join(bytes(plane) for plane in frame) for frame in frames)


def from_program(program, film, words):
    with open(film, "rb") as source:
        run = subprocess.run([program, "-", "-", "TFF=True", *words], stdin=source, capture_output=True)
    if run.returncode:
        sys.exit(f"{' '.join(words)}: {run.stderr.decode()}")
    return run.stdout.partition(b"\n")[2]


def main():
    library, *others = [str(Path(name).resolve()) for name in sys.argv[1:]]
    print("editors see", ring(library))
    vs.core.std.LoadPlugin(library)
    print("VapourSynth", vs.core.core_version.release_major, "sees", vs.core.qtgmc.name)
    if not others:
        return
    program, *films = others
    cases = [shlex.split(line.partition("#")[0]) for line in CASES.read_text(encoding="utf-8").splitlines()]
    wrong = tried = 0
    for film in films:
        clip = open_film(film)
        for words in filter(None, cases):
            tried += 1
            if from_plugin(clip, words) != from_program(program, film, words):
                wrong += 1
                print("DIFFERENT", Path(film).name, *words)
    print(f"{tried} outputs, {wrong} different from the program's")
    sys.exit(wrong > 0 or not tried)


if __name__ == "__main__":
    main()
